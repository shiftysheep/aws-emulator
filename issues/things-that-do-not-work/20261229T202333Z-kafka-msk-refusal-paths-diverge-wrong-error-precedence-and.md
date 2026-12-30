Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-cluster-mutations-notfound-2
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-cluster-mutations-notfound-2 kafka-create-cluster-broker-node-count-zero-and-sixteen kafka-create-cluster-connectivity-network-type-enum kafka-create-cluster-v2-broker-instance-type-length-window kafka-create-replicator-nonexistent-clusters kafka-operate-on-nonexistent-replicator kafka-replicator-create-describe-delete-lifecycle kafka-replicator-crud-notfound-error-paths
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|status
Issue-Key: kafka|CreateCluster|4xx->4xx|$.invalidParameter
Issue-Key: kafka|CreateCluster|4xx->4xx|$.message
Issue-Key: kafka|CreateClusterV2|4xx->4xx|$.invalidParameter
Issue-Key: kafka|CreateClusterV2|4xx->4xx|$.message
Issue-Key: kafka|DescribeReplicator|4xx->4xx|$.message
Issue-Key: kafka|DeleteReplicator|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 3119b0e502c1f3fa91087f7ede50cd70e136862f

# MSK refusal paths diverge: wrong error precedence and wrong BadRequestException/NotFoundException message and invalidParameter text (6 causes)

> _Note: this issue was identified against the code base at commit `3119b0e502c1f3fa91087f7ede50cd70e136862f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivity, CreateCluster, CreateClusterV2, DescribeReplicator, DeleteReplicator

## Description
Six independent refusal-path defects in the kafka (Amazon MSK) emulator, all of the same family: on a request real MSK refuses, the emulator picks the wrong refusal (wrong status/error code, wrong precedence between two checks) or serves its own prose where MSK has a fixed message template plus a populated BadRequestException.invalidParameter. Each cause below must be closed separately; six causes, six fixtures/steps.

=== Cause 1 of 6: UpdateConnectivity on a cluster ARN that does not exist answers 404 NotFoundException instead of the 403 authorization refusal (fixture kafka-cluster-mutations-notfound-2, step task#2) ===
AWS: Smithy (services/service-com-amazonaws-kafka-kafka) models UpdateConnectivity as PUT /v1/clusters/{ClusterArn}/connectivity with ClusterArn a required @httpLabel, and binds BadRequestException(400), ForbiddenException(403), NotFoundException(404), UnauthorizedException(401), InternalServerErrorException(500), ServiceUnavailableException(503). The model does not say which check runs first and does not model AccessDeniedException, so the observed refusal is recorded behavior only: for a cluster ARN in the caller's own account that names no existing cluster, MSK refuses the mutation BEFORE it resolves the resource, answering HTTP 403 with header x-amzn-errortype: AccessDeniedException and the standard IAM message
    User: <caller-principal-arn> is not authorized to perform: kafka:UpdateConnectivity on resource: <clusterArn from the request> because no resource-based policy allows the kafka:UpdateConnectivity action
Fixed text of that template: "User: ", " is not authorized to perform: ", " on resource: ", " because no resource-based policy allows the ", " action". Variable parts, taken from the request and the caller's identity: the caller principal ARN, the action name (service namespace + operation, here kafka:UpdateConnectivity, which appears twice), and the cluster ARN carried in the ClusterArn @httpLabel. The principal ARN and cluster ARN in any one recording are values, not part of the requirement.
Emulator: answers HTTP 404 with x-amzn-errortype: NotFoundException and message "The requested resource doesn't exist." (typographic U+2019 apostrophe) -- i.e. it resolves the cluster first and reports the miss, never reaching the authorization gate.
Why: a client cannot distinguish "you may not mutate this cluster" from "this cluster is gone". Retry/abort logic and IAM test suites calibrated against MSK treat 403/AccessDeniedException as a permanent, non-retryable authorization failure to be surfaced to an operator, and 404/NotFoundException as a resource-lifecycle condition that may be raced or reconciled; swapping them inverts that handling. It also leaks existence information the real control plane deliberately withholds on a mutating cluster API.
Fix: the UpdateConnectivity handler's check ordering -- the authorization gate for kafka:UpdateConnectivity on the target cluster ARN must be evaluated before the cluster lookup, and must emit the 403 AccessDeniedException envelope with the IAM message template above, instead of falling through to the shared MSK not-found path.
Traces: kafka-cluster-mutations-notfound-2#task#2.

=== Cause 2 of 6: CreateCluster with an out-of-range numberOfBrokerNodes answers the generic "Invalid request body" with no invalidParameter (fixture kafka-create-cluster-broker-node-count-zero-and-sixteen, steps task#1 and task#2) ===
AWS: Smithy models CreateCluster (POST /v1/clusters) with NumberOfBrokerNodes targeting __integerMin1Max15 (@range min 1, max 15, required) and binds BadRequestException(400), whose members are invalidParameter (jsonName "invalidParameter", "The parameter that caused the error") and message. The message text is recorded behavior only: for a broker count MSK will not accept for the supplied clientSubnets -- both 0 (below the modeled range) and 16 (above it) in this fixture -- MSK answers HTTP 400, x-amzn-errortype BadRequestException, with
    invalidParameter = "numberOfBrokerNodes"
    message = "The target number of broker nodes must be a multiple of the number of Availability Zones in the Client subnets parameter. For example, for a cluster with subnets in 2 Availability Zones, the target number of brokers must be a multiple of 2."
That whole message is fixed text, including the illustrative "2 Availability Zones"/"multiple of 2" clause (both recorded steps, for 0 and for 16, return the identical string). The variable part of this refusal is not in the message but in invalidParameter, which carries the wire/lowerCamel name of the offending input member, here "numberOfBrokerNodes".
Emulator: HTTP 400 is correct, but invalidParameter is absent from the body entirely and message is the emulator's catch-all "Invalid request body".
Why: BadRequestException.invalidParameter is the modeled, machine-readable field a client uses to point a user at the exact bad member; dropping it forces every caller to parse prose, and the prose it gets is a generic body-rejection that is indistinguishable from a malformed-JSON refusal. Provisioning tooling that branches on invalidParameter == "numberOfBrokerNodes" to recompute the broker count against the AZ count never fires against the emulator.
Fix: CreateCluster's request validation -- the broker-count check must raise BadRequestException populated with invalidParameter = the offending member's wire name and the AZ-multiple message template above, rather than returning the shared generic "Invalid request body" envelope.
Traces: kafka-create-cluster-broker-node-count-zero-and-sixteen#task#1 (numberOfBrokerNodes below the range), kafka-create-cluster-broker-node-count-zero-and-sixteen#task#2 (above the range).

=== Cause 3 of 6: CreateCluster invents its own prose for an unacceptable connectivityInfo.networkType where MSK answers the generic body refusal (fixture kafka-create-cluster-connectivity-network-type-enum, step task#1) ===
AWS: Smithy models BrokerNodeGroupInfo.ConnectivityInfo -> ConnectivityInfo.NetworkType targeting the NetworkType enum with values [IPV4, DUAL]. No message is modeled, so this is recorded behavior only: for the networkType this fixture sends inside brokerNodeGroupInfo.connectivityInfo, MSK refuses with HTTP 400, x-amzn-errortype BadRequestException and message exactly "Invalid request body" -- the whole message is fixed text, with no variable part and no invalidParameter member, i.e. the request is rejected at body validation rather than by a field-specific connectivity check.
Emulator: HTTP 400 is correct, but the message is the emulator's own sentence "Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported." -- wording that real MSK never emits for this request.
Why: the message is part of the error contract. A caller matching MSK's refusal text (or an SDK/tool that surfaces it verbatim) sees a string that exists only in the emulator, so negative-path tests pass against the emulator and fail against AWS, or vice versa -- the exact asymmetry that makes an emulator unusable as a pre-production gate. It also implies a field-specific diagnosis AWS does not give here.
Fix: CreateCluster's request validation / its connectivity-info validator -- the networkType rejection must produce MSK's generic body-validation envelope (message "Invalid request body", no invalidParameter) instead of a hand-written explanatory sentence.
Traces: kafka-create-cluster-connectivity-network-type-enum#task#1.

=== Cause 4 of 6: CreateClusterV2 refuses on brokerNodeGroupInfo.instanceType, with a self-authored valid-values list, where MSK refuses first on the client subnets (fixture kafka-create-cluster-v2-broker-instance-type-length-window, steps task#3 and task#4) ===
AWS: Smithy models CreateClusterV2 (POST /api/v2/clusters) with Provisioned -> ProvisionedRequest.BrokerNodeGroupInfo (required), whose InstanceType targets __stringMin5Max64 (@length min 5, max 64, required) and whose ClientSubnets is a required list of strings. The only constraint the model places on instanceType is that length window -- there is no modeled enum of instance types. Recorded behavior only for the message: for an instanceType inside the 5..64 length window that is not a real MSK instance type, submitted with client subnets that do not exist, MSK does NOT refuse on the instance type; it refuses on the subnets, answering HTTP 400, x-amzn-errortype BadRequestException, with
    invalidParameter = "brokerNodeGroupInfo"
    message = "One or more of the specified client subnets don't exist."   (apostrophe is U+2019 RIGHT SINGLE QUOTATION MARK, not ASCII U+0027)
Both of those are fixed: the message is a fixed sentence with no interpolated value (the offending subnet ids are NOT echoed), and invalidParameter carries the wire name of the enclosing member that failed, "brokerNodeGroupInfo" -- not the leaf member name.
Emulator: HTTP 400 is correct, but it reports invalidParameter = "instanceType" and message "Unsupported InstanceType specified. Valid values: [express.m7g.12xlarge, ... kafka.t3.small]" -- it enforces a closed instance-type allow-list of its own, and it evaluates that check before (or instead of) client-subnet resolution.
Why: two things break at once. (a) Precedence: a caller fixing the first reported problem fixes the instance type, re-submits, and only then discovers the subnets are wrong -- against AWS the subnet error comes first, so remediation loops and error-driven provisioning logic diverge. (b) Shape: invalidParameter names a different member (leaf vs enclosing structure) and the message is emulator-authored prose including a valid-values list AWS does not return, so anything keyed on either field mis-classifies the failure.
Fix: CreateClusterV2's validation ordering and its brokerNodeGroupInfo validator -- resolve clientSubnets (and emit the subnet BadRequestException with invalidParameter "brokerNodeGroupInfo" and the fixed subnet message) before any instance-type check, and drop the self-authored valid-values prose from the refusal MSK answers here.
Traces: kafka-create-cluster-v2-broker-instance-type-length-window#task#3, kafka-create-cluster-v2-broker-instance-type-length-window#task#4.

=== Cause 5 of 6: DescribeReplicator's NotFoundException message omits the "Invalid parameter replicatorArn: " qualification (fixture kafka-create-replicator-nonexistent-clusters, step task#5) ===
AWS: Smithy models DescribeReplicator as GET /replication/v1/replicators/{ReplicatorArn} with ReplicatorArn a required @httpLabel, binding NotFoundException with httpError 404. The message is not modeled, so it is recorded behavior only: for a replicator ARN that names nothing -- never issued, or already deleted -- MSK answers HTTP 404, x-amzn-errortype NotFoundException, with message
    Invalid parameter replicatorArn: The requested resource doesn't exist.
Fixed text: "Invalid parameter ", the separator ": ", and the sentence "The requested resource doesn't exist." whose apostrophe is U+2019. Variable part: the wire/lowerCamel name of the input member that could not be resolved -- "replicatorArn" for this operation, taken from the request. The ARN value itself is not echoed. MSK qualifies the replicator read/delete/update paths this way; its unqualified "The requested resource doesn't exist." is what the cluster/topic/channel/VPC-connection paths return.
Emulator: correct 404 and correct NotFoundException code, but message is the unqualified "The requested resource doesn't exist." -- the "Invalid parameter replicatorArn: " prefix is missing, consistent with the replicator handlers reusing the shared MSK not-found message.
Why: the qualification is how a client tells "the replicatorArn you passed names nothing" from a not-found on some other ARN-bearing member of the same replicator request (a source/target cluster ARN). Message matchers, runbooks and log scrapers calibrated against real MSK fail to match or mis-classify.
Fix: the not-found path of DescribeReplicator's handler -- build the message from a replicator-specific template ("Invalid parameter " + the request's member wire name + ": " + the shared sentence) instead of the shared unqualified MSK not-found message; keep the 404 and the NotFoundException code, and preserve the U+2019 apostrophe. Lookup misses against an already-deleted replicator must take the same path.
Not covered by an open issue carrying these replay keys: open issue 20261228T205600Z-kafka-msk-replicator-arn-notfoundexception-message-omits-the-invalid.md describes the same root cause from the BEHAVIORAL corpus, but carries only behavioral check ids -- these wire fixtures/steps are not bound to it, so a fixer validating against it would never replay them. Close both together if it is still open.
Traces: kafka-create-replicator-nonexistent-clusters#task#5; same cluster: kafka-operate-on-nonexistent-replicator#task#1, kafka-replicator-create-describe-delete-lifecycle#task#7, kafka-replicator-crud-notfound-error-paths#task#2.

=== Cause 6 of 6: DeleteReplicator's NotFoundException message omits the same "Invalid parameter replicatorArn: " qualification (fixture kafka-operate-on-nonexistent-replicator, step task#3) ===
AWS: Smithy models DeleteReplicator as DELETE /replication/v1/replicators/{ReplicatorArn} with ReplicatorArn a required @httpLabel (and CurrentVersion as @httpQuery currentVersion), binding NotFoundException with httpError 404. Message is recorded behavior only and is the same template as Cause 5: HTTP 404, NotFoundException, message "Invalid parameter replicatorArn: The requested resource doesn't exist." -- fixed prefix "Invalid parameter " + ": " + the U+2019 sentence, with the input member's wire name ("replicatorArn") as the only variable part.
Emulator: 404 and NotFoundException are correct; message is the unqualified "The requested resource doesn't exist.".
Why: as Cause 5 -- delete-idempotency and teardown logic that asserts on MSK's parameter-qualified refusal text cannot match the emulator's, so a re-delete of an already-deleted replicator is classified differently against the emulator than against AWS.
Fix: the not-found path of DeleteReplicator's handler, the same replicator-specific message template as Cause 5 (the two handlers share the defect but are separate code paths, so both must be changed).
Traces: kafka-operate-on-nonexistent-replicator#task#3; same cluster: kafka-replicator-crud-notfound-error-paths#task#4.

Scope note: the seventh divergence in this replay (DescribeTopic topic-level config defaults) is already owned by open issue 20261227T164424Z-kafka-msk-describetopic-reports-wrong-topic-level-config-defaults.md and is deliberately not filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator: 364 steps, 350 passed, 14 mismatched, 0 errored, 0 blocked (score 96.2%); all divergences on service "kafka". Seven clusters; the DescribeTopic cluster is owned by an existing issue, the six below are net-new.

Cause 1 - UpdateConnectivity, fixture kafka-cluster-mutations-notfound-2 step task#2 (1 step):
  expected: HTTP 403, x-amzn-errortype = AccessDeniedException,
            message = "User: <principal-arn> is not authorized to perform: kafka:UpdateConnectivity on resource: <cluster-arn> because no resource-based policy allows the kafka:UpdateConnectivity action"
            (recorded instance used principal arn:aws:iam::000000000000:user/emulator and a cluster ARN for a cluster that does not exist; both are values, not requirements)
  actual:   HTTP 404, x-amzn-errortype = NotFoundException, message = "The requested resource doesn't exist."
  divergence keys: status, $.message, $headers.x-amzn-errortype

Cause 2 - CreateCluster, fixture kafka-create-cluster-broker-node-count-zero-and-sixteen steps task#1, task#2 (2 steps):
  expected: HTTP 400, $.invalidParameter = "numberOfBrokerNodes",
            $.message = "The target number of broker nodes must be a multiple of the number of Availability Zones in the Client subnets parameter. For example, for a cluster with subnets in 2 Availability Zones, the target number of brokers must be a multiple of 2."
  actual:   HTTP 400, $.invalidParameter MISSING (None), $.message = "Invalid request body"

Cause 3 - CreateCluster, fixture kafka-create-cluster-connectivity-network-type-enum step task#1 (1 step):
  expected: HTTP 400, $.message = "Invalid request body"
  actual:   HTTP 400, $.message = "Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported."

Cause 4 - CreateClusterV2, fixture kafka-create-cluster-v2-broker-instance-type-length-window steps task#3, task#4 (2 steps):
  expected: HTTP 400, $.invalidParameter = "brokerNodeGroupInfo",
            $.message = "One or more of the specified client subnets don't exist." (U+2019 apostrophe)
  actual:   HTTP 400, $.invalidParameter = "instanceType",
            $.message = "Unsupported InstanceType specified. Valid values: [express.m7g.12xlarge, express.m7g.16xlarge, express.m7g.2xlarge, express.m7g.4xlarge, express.m7g.8xlarge, express.m7g.large, express.m7g.xlarge, kafka.m5.12xlarge, kafka.m5.16xlarge, kafka.m5.24xlarge, kafka.m5.2xlarge, kafka.m5.4xlarge, kafka.m5.8xlarge, kafka.m5.large, kafka.m5.xlarge, kafka.m7g.12xlarge, kafka.m7g.16xlarge, kafka.m7g.2xlarge, kafka.m7g.4xlarge, kafka.m7g.8xlarge, kafka.m7g.large, kafka.m7g.xlarge, kafka.t3.small]"

Cause 5 - DescribeReplicator, representative fixture kafka-create-replicator-nonexistent-clusters step task#5 (4 steps in cluster: + kafka-operate-on-nonexistent-replicator#task#1, kafka-replicator-create-describe-delete-lifecycle#task#7, kafka-replicator-crud-notfound-error-paths#task#2):
  expected: HTTP 404, NotFoundException, $.message = "Invalid parameter replicatorArn: The requested resource doesn't exist."
  actual:   HTTP 404, NotFoundException, $.message = "The requested resource doesn't exist."

Cause 6 - DeleteReplicator, representative fixture kafka-operate-on-nonexistent-replicator step task#3 (2 steps in cluster: + kafka-replicator-crud-notfound-error-paths#task#4):
  expected: HTTP 404, NotFoundException, $.message = "Invalid parameter replicatorArn: The requested resource doesn't exist."
  actual:   HTTP 404, NotFoundException, $.message = "The requested resource doesn't exist."

Model grounding (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json):
- UpdateConnectivity: PUT /v1/clusters/{ClusterArn}/connectivity, ClusterArn required @httpLabel; errors BadRequestException(400), ForbiddenException(403), NotFoundException(404), UnauthorizedException(401). AccessDeniedException is not modeled -> recorded behavior only.
- CreateCluster: POST /v1/clusters; NumberOfBrokerNodes -> __integerMin1Max15 (@range 1..15, required); BadRequestException(400) members invalidParameter + message.
- ConnectivityInfo.NetworkType -> enum NetworkType values [IPV4, DUAL].
- CreateClusterV2: POST /api/v2/clusters; ProvisionedRequest.BrokerNodeGroupInfo required; BrokerNodeGroupInfo.InstanceType -> __stringMin5Max64 (@length 5..64, required), ClientSubnets required list; no instance-type enum is modeled.
- DescribeReplicator GET /replication/v1/replicators/{ReplicatorArn} and DeleteReplicator DELETE /replication/v1/replicators/{ReplicatorArn}: ReplicatorArn required @httpLabel, NotFoundException httpError 404; no message constraint -> message text is recorded behavior only.

## Steps to Reproduce
Boot the emulator and point an MSK (kafka) client at its data listener. Then, per cause:

Cause 1 (kafka-cluster-mutations-notfound-2#task#2): call UpdateConnectivity(ClusterArn=<an in-account cluster ARN that names no existing cluster>, CurrentVersion=<any>, ConnectivityInfo={...}). Emulator: HTTP 404 NotFoundException "The requested resource doesn't exist." AWS: HTTP 403 AccessDeniedException "User: <principal> is not authorized to perform: kafka:UpdateConnectivity on resource: <that ARN> because no resource-based policy allows the kafka:UpdateConnectivity action".

Cause 2 (kafka-create-cluster-broker-node-count-zero-and-sixteen#task#1 and #task#2): POST /v1/clusters (CreateCluster) with a valid brokerNodeGroupInfo/kafkaVersion and numberOfBrokerNodes = 0, then again with 16, bypassing client-side @range validation. Emulator: 400 with message "Invalid request body" and no invalidParameter. AWS: 400 with invalidParameter "numberOfBrokerNodes" and the AZ-multiple message.

Cause 3 (kafka-create-cluster-connectivity-network-type-enum#task#1): CreateCluster with brokerNodeGroupInfo.connectivityInfo.networkType set to the value this fixture sends. Emulator: 400 "Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported." AWS: 400 "Invalid request body".

Cause 4 (kafka-create-cluster-v2-broker-instance-type-length-window#task#3 and #task#4): POST /api/v2/clusters (CreateClusterV2) with provisioned.brokerNodeGroupInfo.instanceType set to a 5..64-character string that is not a real MSK instance type AND clientSubnets listing subnet ids that do not exist. Emulator: 400, invalidParameter "instanceType", valid-values prose. AWS: 400, invalidParameter "brokerNodeGroupInfo", message "One or more of the specified client subnets don't exist.".

Cause 5 (kafka-create-replicator-nonexistent-clusters#task#5): GET /replication/v1/replicators/<a replicator ARN that was never issued> (DescribeReplicator). Emulator message lacks the "Invalid parameter replicatorArn: " prefix.

Cause 6 (kafka-operate-on-nonexistent-replicator#task#3): DELETE /replication/v1/replicators/<that same never-issued ARN> (DeleteReplicator), and also re-delete an already-deleted replicator. Same missing prefix.

To confirm a fix, re-replay the wire fixtures listed under each cause (trace set simparity-wire-aws-v1): kafka-cluster-mutations-notfound-2#task#2, kafka-create-cluster-broker-node-count-zero-and-sixteen#task#1/#task#2, kafka-create-cluster-connectivity-network-type-enum#task#1, kafka-create-cluster-v2-broker-instance-type-length-window#task#3/#task#4, kafka-create-replicator-nonexistent-clusters#task#5 (+ kafka-operate-on-nonexistent-replicator#task#1, kafka-replicator-create-describe-delete-lifecycle#task#7, kafka-replicator-crud-notfound-error-paths#task#2), kafka-operate-on-nonexistent-replicator#task#3 (+ kafka-replicator-crud-notfound-error-paths#task#4).
