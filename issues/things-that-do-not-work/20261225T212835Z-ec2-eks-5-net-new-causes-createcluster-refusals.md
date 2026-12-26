Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule ec2__eks.create-cluster-ipv6-family-on-ipv4-only-subnets-rejected ec2__eks.create-cluster-with-aws-prefixed-tag-key-rejected ec2__eks.create-local-cluster-in-a-regional-subnet-rejected ec2__eks.create-cluster-unknown-egress-mode-rejected-without-enis
Issue-Key: ec2__eks.create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule|run#31|AssertionError|assert got == want, f"one deleted subnet should be refused as missing {want!r}; got {got!r}"
Issue-Key: ec2__eks.create-cluster-ipv6-family-on-ipv4-only-subnets-rejected|run#27|AssertionError|assert got == ("InvalidParameterException",
Issue-Key: ec2__eks.create-cluster-with-aws-prefixed-tag-key-rejected|run#12|AssertionError|assert got == ("BadRequestException", _RESERVED_MESSAGE), (
Issue-Key: ec2__eks.create-local-cluster-in-a-regional-subnet-rejected|run#23|AssertionError|assert sorted(listed) == sorted(subnets), (
Issue-Key: ec2__eks.create-cluster-unknown-egress-mode-rejected-without-enis|_poll#41|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: c0333aa8dd667117c2c114d9a04a8ffa1b06c206

# ec2__eks: 5 net-new causes — CreateCluster refusals carry EC2's wrapped message, the wrong IPv6-subnet and reserved-tag sentences, a malformed outpost-subnet list, and the unknown-egress-mode flow reaches no verdict

> _Note: this issue was identified against the code base at commit `c0333aa8dd667117c2c114d9a04a8ffa1b06c206`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Five independent root causes behind the ec2__eks CreateCluster refusal surface. All five are in one service, so they are bundled; all five must be closed before this issue is submitted.

Cause 1 of 5: a CreateCluster refused because one of its subnets does not exist relays EC2's whole wrapped error string instead of EKS's own sentence.
  AWS: EKS validates `resourcesVpcConfig.subnetIds` against EC2 before the two-availability-zone rule and refuses with `InvalidParameterException` (Smithy: EKS CreateCluster errors include InvalidParameterException, client, HTTP 400) whose Message is exactly `The subnet ID '<subnet-id>' does not exist`. The fixed text is `The subnet ID '<id>' does not exist`; the quoted id is the offending SubnetIds entry from the request. EKS does not append EC2's service/status/request-id trailer: the caller is talking to EKS, not EC2.
  Emulator: the Message is `The subnet ID '<subnet-id>' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <id>; Proxy: null)` — EKS's sentence with EC2's SDK wrapper glued on. The code is right, the message is not.
  Why: a client matching the documented EKS sentence (or parsing the subnet id out of it) sees an unparseable message containing another service's name, status code and error code, and a per-run request id that is not part of any requirement.
  Fix: the EKS CreateCluster handler's subnet-validation path — it must raise EKS's own InvalidParameterException message rather than forwarding the EC2 client error's display string.
  Traces: ec2__eks.create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule.

Cause 2 of 5: the ipFamily=ipv6-on-IPv4-only-subnets refusal uses an emulator-authored sentence.
  AWS: `kubernetesNetworkConfig.ipFamily` is the IpFamily enum (Smithy: values `ipv4`, `ipv6`) and its documentation states that when `ipv6` is specified the VPC and subnets must have both IPv4 and IPv6 CIDR blocks assigned. CreateCluster against IPv4-only subnets is refused with `InvalidParameterException` and the message `Subnets specified must have ipv6 cidr block associated for an ipv6 cluster` — a fixed sentence that names no ids.
  Emulator: the same request is refused with `InvalidParameterException` but the message `Subnets [<subnet-id>, <subnet-id>] must have both IPv4 and IPv6 CIDR blocks assigned to them` — different fixed text, and it interpolates the request's subnet ids into a message AWS keeps id-free.
  Why: a client asserting on, or branching on, the documented sentence does not recognise the refusal; tooling that reads the message as an id list gets ids AWS never puts there.
  Fix: the ipFamily validation in the EKS CreateCluster handler — the refusal message text.
  Traces: ec2__eks.create-cluster-ipv6-family-on-ipv4-only-subnets-rejected.

Cause 3 of 5: the reserved `aws:` tag-key refusal uses the system-tag mutation sentence instead of the tag-key sentence.
  AWS: CreateCluster with a tag key beginning `aws:` (case insensitive) is refused with `BadRequestException` and the message `Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)` — fixed text with no variable part. (BadRequestException is not in CreateCluster's modeled error list, so this is recorded behavior; the message is the requirement.)
  Emulator: the code is right, `BadRequestException`, but the message is `Caller is an end user and not allowed to mutate system tags` — the sentence for a different refusal class entirely.
  Why: a client cannot tell a reserved-tag-key rejection from a system-tag authorization failure, and retry/repair logic keyed on the documented sentence does not fire.
  Fix: the tag validation in the EKS CreateCluster handler — the reserved-prefix branch and its message.
  Traces: ec2__eks.create-cluster-with-aws-prefixed-tag-key-rejected.

Cause 4 of 5: the local (Outpost) cluster refusal does not name exactly the subnets the request sent.
  AWS: CreateCluster carrying `outpostConfig` whose `resourcesVpcConfig.subnetIds` are regional (not Outpost) subnets is refused with `InvalidParameterException` and the message `Subnets(<id>,<id>,...) are not part of any outpost` — fixed text `Subnets(<comma-separated subnet ids>) are not part of any outpost`, where the id list is exactly the SubnetIds sent (in any order) and nothing else.
  Emulator: the refusal's message does not carry exactly that set — the ids parsed out of the `Subnets(...)` segment are not the ids the request sent, so the message is not the documented template filled from the request.
  Why: a client that reads the refused subnets out of the message to repair the request gets the wrong set, and an exact-message comparison against the documented form fails.
  Fix: the outpostConfig subnet validation in the EKS CreateCluster handler — the message must be built from the request's own SubnetIds.
  Traces: ec2__eks.create-local-cluster-in-a-regional-subnet-rejected.

Cause 5 of 5: the controlPlaneEgressMode enum-violation flow reaches no verdict — the check is killed at its 60 s budget.
  AWS: `resourcesVpcConfig.controlPlaneEgressMode` is the ControlPlaneEgressModeType enum (Smithy: `AWS_MANAGED`, `CUSTOMER_ROUTED`, default AWS_MANAGED). A value outside the enum is refused with `InvalidParameterException` and the message `Invalid controlPlaneEgressMode "<value>" specified. Valid options are "AWS_MANAGED" and "CUSTOMER_ROUTED"` — fixed text with the rejected value quoted from the request; DescribeCluster then answers `ResourceNotFoundException` / `No cluster found for name: <name>.`, ListClusters omits the name, and no ENI is placed in the subnets. The identical request with AWS_MANAGED is accepted as CREATING and later places control-plane ENIs described as `Amazon EKS <cluster>` in those subnets.
  Emulator: the check is killed at its 60 s budget with nothing graded — neither the enum refusal, nor the no-cluster/no-ENI aftermath, nor the AWS_MANAGED control arm is reached. The open issue 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md describes a related activation-prefix stall for other ec2__eks flows but does not carry this check.
  Why: a client sending an out-of-enum egress mode receives no answer at all instead of an immediate 400, and nothing downstream of CreateCluster in this flow is observable.
  Fix: the EKS CreateCluster path reached by this flow — the controlPlaneEgressMode enum validation must refuse synchronously, and the cluster create/describe prefix must settle inside a client session. Hypothesis: the create-and-poll prefix (CreateVpc/CreateSubnet/CreateRole → CreateCluster → DescribeCluster) never converges; the recording states only that AWS answers the whole flow inside the budget.
  Traces: ec2__eks.create-cluster-unknown-egress-mode-rejected-without-enis.

## Evidence
Cause 1 — expected ('InvalidParameterException', "The subnet ID 'subnet-...' does not exist"); got ('InvalidParameterException', "The subnet ID 'subnet-...' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <id>; Proxy: null)").

Cause 2 — expected ('InvalidParameterException', 'Subnets specified must have ipv6 cidr block associated for an ipv6 cluster'); got ('InvalidParameterException', 'Subnets [subnet-..., subnet-...] must have both IPv4 and IPv6 CIDR blocks assigned to them').

Cause 3 — expected ('BadRequestException', 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)'); got ('BadRequestException', 'Caller is an end user and not allowed to mutate system tags').

Cause 4 — expected ('InvalidParameterException', 'Subnets(<the two SubnetIds sent>) are not part of any outpost'); got a refusal whose Subnets(...) segment names two ids that are not the two subnets the request sent (AssertionError: the refusal names 2 subnet(s), not exactly the 2 sent).

Cause 5 — expected ('InvalidParameterException', 'Invalid controlPlaneEgressMode "CUSTOMER_MANAGED" specified. Valid options are "AWS_MANAGED" and "CUSTOMER_ROUTED"'), then DescribeCluster ('ResourceNotFoundException', 'No cluster found for name: <name>.'), no listed cluster, no ENI in the subnets, and an accepted AWS_MANAGED twin returning status CREATING. Actual: 'Check timed out after 60.0s' — nothing graded.

## Steps to Reproduce
Common setup: a VPC with two subnets in two availability zones and an IAM role trusted by eks.amazonaws.com carrying AmazonEKSClusterPolicy.

Cause 1: delete one of the two subnets, then call eks CreateCluster with resourcesVpcConfig.subnetIds containing the deleted subnet and compare Error.Message with "The subnet ID '<id>' does not exist".

Cause 2: with both subnets IPv4-only, call CreateCluster with kubernetesNetworkConfig={'ipFamily': 'ipv6'} and compare the message with 'Subnets specified must have ipv6 cidr block associated for an ipv6 cluster'.

Cause 3: call CreateCluster with tags containing the key 'aws:cost-center' and compare (Code, Message) with ('BadRequestException', 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)').

Cause 4: call CreateCluster with outpostConfig={'outpostArns': [<outpost arn>], 'controlPlaneInstanceType': 'm5.large'} and regional subnetIds; parse the ids out of the Subnets(...) segment of the message and compare them, as a set, with the subnetIds sent.

Cause 5: call CreateCluster with resourcesVpcConfig.controlPlaneEgressMode='CUSTOMER_MANAGED' and observe that the request does not answer inside a 60 s client budget.

Replay: run the behavioral suite and re-replay the five check ids in trace_ids.
