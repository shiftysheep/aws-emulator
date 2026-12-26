Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.browser-vpc-network-mode-requires-real-vpc-config
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control.browser-vpc-network-mode-requires-real-vpc-config|run#10|AssertionError|assert not _subnet_exists(ctx, absent_subnet), (
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: bd5229ed75ca90c2b876eff9c3b9d983eefc7d27

# ec2 resource ids are a dense monotonic counter (subnet-00000000000000160, ...161), so an id derived from a live subnet id resolves to another live subnet instead of InvalidSubnetID.NotFound

> _Note: this issue was identified against the code base at commit `bd5229ed75ca90c2b876eff9c3b9d983eefc7d27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubnet

## Description
Cause 1 of 1: EC2 mints every long resource id from one shared monotonic counter printed as 17 hexadecimal digits, so the ids an account holds are adjacent integers and a well-formed id derived by altering the last character of a live id is itself a live resource.

AWS: EC2 allots a long resource id out of a wide space — `<prefix>-` plus 17 lowercase hex digits — and the digits carry no ordinal, so two resources created one after another do not get adjacent ids and an id obtained by changing one character of a live subnet id is, with overwhelming probability, an id the account does not hold. Asked for such an id, DescribeSubnets refuses with HTTP 400 `InvalidSubnetID.NotFound` and the message `The subnet ID '<subnet-id>' does not exist` — fixed text `The subnet ID '` … `' does not exist`, with the subnet id taken verbatim from the request's `SubnetIds`. The Smithy model constrains none of this (`smithy_query(query="shape",shape="SubnetId")` is a bare `string`, no `@pattern`), so the id FORM here is recorded behavior only; what the recording and the check both rest on is that a derived id names nothing.

Emulator: `ComAmazonawsEc2Amazonec2State::next_id` increments one store-wide counter and formats it as `{prefix}-{:017x}`, and `insert_subnet` mints a subnet id through it. Consecutive creates therefore get ids that differ in their last digit (`subnet-0000000000000015f`, `subnet-00000000000000160`, `subnet-00000000000000161`). The replay shows this directly: the check created its own VPC and two subnets, derived an "absent" id from the first subnet's id by rewriting its last character, and DescribeSubnets answered that derived id with a populated `Subnets` list instead of `InvalidSubnetID.NotFound` — `AssertionError: premise broken: 'subnet-00000000000000160' actually exists in this account, so the negative would assert nothing`. (DescribeSubnets' own unknown-id refusal is correct; the defect is that the id was issued at all.) The emulator's EC2 state file already carries the right mint beside the wrong one — `mint_allotted_long_id`, documented as spreading the counter precisely because "the digits of an id it issues carry no ordinal a reader could count with, derive its neighbour from or guess the next of" — but subnets (and the other resources on `next_id`) do not use it.

Why: a client gets a wrong resource rather than a refusal. An off-by-one or mistyped subnet id silently names a DIFFERENT live subnet, so a VPC-bound create can be placed in a subnet the caller never asked for; id-space probing resolves neighbours of any id the caller legitimately holds; and any client that validates or correlates ids by the form AWS issues them in sees a run of `0`s with two significant digits. In this run the dense id space also stopped the VPC-mode browser scenario before it ran, so CreateBrowser's `networkMode=VPC` behaviour (refusal with no `vpcConfig`, refusal or non-READY settle for a nonexistent subnet, and the echo of subnets/securityGroups back through GetBrowser) is left entirely unverified.

Note on attribution: the suite lists this check under `### bedrock-agentcore-control`, so that is the issue's service, but the defective component is the EC2 crate the check's fixture builds its VPC with.

Fix: the EC2 resource-id mint — route subnet (and the other `next_id` callers) through the allotted-id mint already present in the same state module, so an id this service issues carries no ordinal and a neighbouring id is not a live resource. Nothing about the refusal path needs changing.

Traces: bedrock-agentcore-control.browser-vpc-network-mode-requires-real-vpc-config.

## Evidence
Failing check: bedrock-agentcore-control.browser-vpc-network-mode-requires-real-vpc-config [mismatch]

Replay output:
  File "check_bedrock_agentcore_control_browser_vpc_network_mode_requires_real_vpc_config.py", line 56, in run
    assert not _subnet_exists(ctx, absent_subnet), (
  AssertionError: premise broken: 'subnet-00000000000000160' actually exists in this account, so the negative would assert nothing

Expected (AWS): the check creates its own VPC and two subnets, then derives a well-formed id by rewriting the last character of the first subnet's id. In AWS that id names nothing, so DescribeSubnets(SubnetIds=[<derived id>]) answers HTTP 400 `InvalidSubnetID.NotFound`, message `The subnet ID '<derived id>' does not exist` (fixed text `The subnet ID '` / `' does not exist`; the id is the request's value). The check then goes on to exercise CreateBrowser networkMode=VPC.

Actual (emulator): DescribeSubnets returns a non-empty `Subnets` list for the derived id `subnet-00000000000000160` — the id is a live subnet of the account, because ids are consecutive integers (`...15f`, `...160`, `...161`).

Code, in the checkout:
  services/service-com-amazonaws-ec2-amazonec2/src/state/vpcs_and_security_groups.rs:45-48
    pub fn next_id(&mut self, prefix: &str) -> String {
        self.id_counter = self.id_counter.saturating_add(1);
        format!("{prefix}-{:017x}", self.id_counter)
    }
  services/service-com-amazonaws-ec2-amazonec2/src/state/vpcs_and_security_groups.rs:609
    let subnet_id = self.next_id("subnet");
  services/service-com-amazonaws-ec2-amazonec2/src/state/vpcs_and_security_groups.rs:73-82 — `mint_allotted_long_id`, the non-ordinal mint already in the same file, unused by subnets.
  services/service-com-amazonaws-ec2-amazonec2/src/ops/create_subnet.rs:503 — CreateSubnet calls `insert_subnet`.
  services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_subnets.rs:251-258 — the unknown-id refusal, which is correct and simply never reached.

Model: SubnetId / VpcId are bare `string` shapes with no `@pattern` (ec2 Smithy model), so the 17-hex-digit long-id form is recorded behavior only.

## Steps to Reproduce
1. Against the emulator, create a VPC and two subnets in it:
   aws ec2 create-vpc --cidr-block 10.181.0.0/16
   aws ec2 create-subnet --vpc-id <vpc> --cidr-block 10.181.0.0/24 --availability-zone <az1>
   aws ec2 create-subnet --vpc-id <vpc> --cidr-block 10.181.1.0/24 --availability-zone <az2>
2. Observe the two SubnetIds: they are consecutive (e.g. ...160 and ...161), i.e. one shared counter printed as 17 hex digits.
3. Take the first subnet id and rewrite only its last character (e.g. trailing '1' -> '0') to build a well-formed id the caller never received:
   aws ec2 describe-subnets --subnet-ids subnet-00000000000000160
4. Observed: HTTP 200 with a populated Subnets list — the derived id is a live subnet of the account.
   Expected: HTTP 400 InvalidSubnetID.NotFound, "The subnet ID 'subnet-00000000000000160' does not exist".
5. Equivalently, replay the suite check bedrock-agentcore-control.browser-vpc-network-mode-requires-real-vpc-config: it aborts at its premise assertion before any CreateBrowser VPC-mode behaviour is exercised.
