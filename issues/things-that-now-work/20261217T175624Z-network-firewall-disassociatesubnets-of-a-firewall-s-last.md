Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.disassociate-last-subnet-rejected network-firewall.subnet-change-protection-blocks-associate-rejected
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: 3e7f6c010b98c907cb5cd11deb43e9b812878890

# network-firewall: DisassociateSubnets of a firewall's last subnet mapping never answers — the scenario stalls and is killed at the replay budget with no refusal, no unchanged mapping and no positive control

> _Note: this issue was identified against the code base at commit `3e7f6c010b98c907cb5cd11deb43e9b812878890`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateSubnets

## Description
One net-new root cause in the network-firewall service (1 of 1).

Cause 1 of 1: a DisassociateSubnets that would strip a firewall's LAST remaining subnet mapping produces no answer at all — the whole subnet-mapping scenario (refusal, inert-effect read, and the two-subnet positive control) stalls and is cut off by the replay budget.
Failing check: network-firewall.disassociate-last-subnet-rejected

AWS: Smithy com.amazonaws.networkfirewall#DisassociateSubnets (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json) takes FirewallArn (ResourceArn, length 1-256, pattern ^arn:aws) or FirewallName, an optional UpdateToken, and the required SubnetIds (AzSubnets); it returns FirewallArn/FirewallName/SubnetMappings/UpdateToken and models InvalidRequestException, InvalidOperationException, InvalidTokenException, ResourceNotFoundException and ThrottlingException (all client, HTTP 400) plus InternalServerError (500). AssociateSubnets and DeleteFirewall are modeled with the same client-error set. The at-least-one-mapping rule itself is recorded behavior only: a DisassociateSubnets that would leave a firewall with zero subnet mappings is refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]". In that message the fixed text is "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [" … "]" and the ONLY variable part is the bracketed value, which is the SubnetIds entry taken from the request — never a literal subnet id from one run. The refusal is inert: a subsequent DescribeFirewall still reports that mapping. The positive control also succeeds on AWS: once AssociateSubnets has mapped a second subnet in another AZ, DisassociateSubnets of the first subnet succeeds and DescribeFirewall then reports only the second mapping. Every call in this flow (CreateFirewallPolicy, CreateFirewall, DescribeFirewall, AssociateSubnets, DisassociateSubnets, DeleteFirewall, DeleteFirewallPolicy) is synchronous on AWS and its state converges in seconds, so none of them spins.

Emulator: the check reaches no verdict — replay reports "the check timed out: its process outlived its 60s budget and was killed". No HTTP status, no error code, no message and no final SubnetMappings are observed, so from the emulator's side it is not even knowable whether the at-least-one-mapping invariant is enforced; the scenario can neither pass nor fail. Hypothesis (neither the model nor the replay output names the stalling call): the scenario's calls are CreateVpc + the vpc_available waiter, CreateSubnet, CreateFirewallPolicy, CreateFirewall, DescribeFirewall (for the UpdateToken), DisassociateSubnets of the only mapped subnet, DescribeAvailabilityZones, a second CreateSubnet, AssociateSubnets, DisassociateSubnets, DescribeFirewall, and then the teardown's DeleteFirewall followed by DescribeFirewall polled until ResourceNotFoundException (up to 90 polls at 5 s), DeleteFirewallPolicy retried while it reads InvalidOperationException (up to 300 s), and DeleteSubnet/DeleteVpc retried while they read DependencyViolation (up to 180 s each) — a subnet-mapping change, a firewall deletion, or a dependency release that never converges inside one of those loops consumes the entire budget. Sibling network-firewall checks that build the same VPC/subnet/policy/firewall through the same helper do complete, which points at the subnet-mapping change or the drain that follows it rather than at firewall creation.

Why: a client cannot learn that stripping a firewall's only subnet is refused — instead of an answer it gets a hang. A firewall left with zero subnet mappings has no endpoint and inspects nothing, so code that relies on AWS refusing that call is validated against nothing here. Worse, a non-converging mapping change or deletion blocks every subsequent subnet-mapping and teardown workflow built on the emulator instead of failing fast, and any client waiter polling DescribeFirewall for a terminal state never returns.

Fix: the Network Firewall DisassociateSubnets handler and the firewall-state convergence it shares with AssociateSubnets and DeleteFirewall. Removing the last mapping must be refused promptly with InvalidRequestException carrying AWS's message (the request's SubnetIds entry filling the `parameter: [...]` suffix) while leaving SubnetMappings intact; AssociateSubnets/DisassociateSubnets and DeleteFirewall must drive the firewall's status to a terminal state and release the subnet/VPC dependency so the scenario completes.

Traces: network-firewall.disassociate-last-subnet-rejected.

Related open issues, named because the replay report does NOT record either of them as covering this check (it is marked neither OWNED nor ALREADY FILED, so its replay key is not carried anywhere a fixer is gated on): 20261217T031954Z-network-firewall-2-net-new-causes-listfirewallpoliciesv2-refuses.md describes the same stall as its Cause 2, and 20261217T110035Z-network-firewall-the-last-subnet-disassociatesubnets-scenario-never.md re-grounds it as well. If either is being worked, close this one with it. The remaining open network-firewall issues do not cover it: 20261217T020654Z-network-firewall-firewallpolicyv2response-is-built-from-the-v1.md concerns FirewallPolicyV2Response content, 20261217T020654Z-network-firewall-aws-managed-stateful-rule-groups-are.md concerns AWS-managed rule groups, and 20261201T171133Z-network-firewall-a-stateful-drop-rule-is-never.md concerns data-plane enforcement.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving; overall 35/52 passed, 67.3%; network-firewall 24/28 passed, 4 failed — the other failures in this service are marked OWNED by existing issues and are excluded here).

[mismatch] network-firewall.disassociate-last-subnet-rejected
Error reported by replay: "the check timed out: its process outlived its 60s budget and was killed".

Setup the check performs before the assertion: CreateVpc CidrBlock=10.88.0.0/16 (+ the vpc_available waiter), DescribeAvailabilityZones(Filters=[{Name:state,Values:[available]}]), CreateSubnet 10.88.1.0/24 in the first available AZ, CreateFirewallPolicy with FirewallPolicy={"StatelessDefaultActions":["aws:forward_to_sfe"],"StatelessFragmentDefaultActions":["aws:forward_to_sfe"]}, CreateFirewall(FirewallName=<unique>, FirewallPolicyArn=<policy arn>, VpcId=<vpc>, SubnetMappings=[{"SubnetId":"<subnet>"}], DeleteProtection=false, SubnetChangeProtection=false, FirewallPolicyChangeProtection=false), DescribeFirewall for the UpdateToken.

Failing call: nfw.disassociate_subnets(FirewallArn=<firewall arn>, SubnetIds=[<the only mapped subnet>]).

Expected (recorded AWS behavior): a ClientError with HTTP 400, Error.Code="InvalidRequestException" and Error.Message="availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<that subnet id>]" — fixed text with the request's own SubnetIds entry inside the brackets; then DescribeFirewall still reports exactly that one SubnetMappings entry; then AssociateSubnets with a second subnet 10.88.2.0/24 in another AZ succeeds and DisassociateSubnets of the first leaves only the second mapped.

Actual: the process never reaches any assertion — it is killed at the 60 s budget, so no HTTP status, no error code, no message and no SubnetMappings are produced at all.

Model consulted: smithy_query query=operation operation=DisassociateSubnets,AssociateSubnets,DeleteFirewall on services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json — DisassociateSubnets input {UpdateToken, FirewallArn, FirewallName, SubnetIds (required)}, output {FirewallArn, FirewallName, SubnetMappings, UpdateToken}, errors InvalidRequestException/InvalidOperationException/InvalidTokenException/ResourceNotFoundException/ThrottlingException (client, 400) and InternalServerError (500). The model states nothing about the last-mapping rule; that part is recorded behavior only.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from it.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and replay network-firewall.disassociate-last-subnet-rejected — it is killed at the 60 s budget with no verdict.
3. By hand against the emulator, timing each call: CreateVpc CidrBlock=10.88.0.0/16 and wait for it to be available; DescribeAvailabilityZones(Filters=[{Name:state,Values:[available]}]); CreateSubnet VpcId=<vpc> CidrBlock=10.88.1.0/24 AvailabilityZone=<first AZ>; CreateFirewallPolicy(FirewallPolicyName=<name>, FirewallPolicy={"StatelessDefaultActions":["aws:forward_to_sfe"],"StatelessFragmentDefaultActions":["aws:forward_to_sfe"]}); CreateFirewall(FirewallName=<name>, FirewallPolicyArn=<policy arn>, VpcId=<vpc>, SubnetMappings=[{"SubnetId":"<subnet>"}]); DescribeFirewall(FirewallArn=<arn>) for the UpdateToken.
4. Call DisassociateSubnets(FirewallArn=<arn>, SubnetIds=["<the only subnet>"]). Expect an immediate HTTP 400 InvalidRequestException "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<that subnet id>]"; then DescribeFirewall must still show that mapping.
5. Then CreateSubnet 10.88.2.0/24 in a second AZ, AssociateSubnets(FirewallArn=<arn>, SubnetMappings=[{"SubnetId":"<subnet2>"}]), DisassociateSubnets(FirewallArn=<arn>, SubnetIds=["<subnet1>"]), DescribeFirewall — only subnet2 must remain mapped.
6. Then tear down: DeleteFirewall(FirewallArn=<arn>) followed by DescribeFirewall polled until ResourceNotFoundException, DeleteFirewallPolicy(FirewallPolicyArn=<policy arn>), DeleteSubnet for both subnets, DeleteVpc. Note which call fails to converge (keeps returning a non-terminal status, InvalidOperationException, or DependencyViolation) — that loop is what consumes the whole replay budget.
