Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: network-firewall.disassociate-last-subnet-rejected network-firewall.subnet-change-protection-blocks-associate-rejected
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: c881da5cb0823dd475f55728bd23fcf8f15093db

# network-firewall: the last-subnet DisassociateSubnets scenario reaches no verdict — the check is killed at the 60s replay budget, so neither the InvalidRequestException refusal, its inert effect, nor the two-subnet positive control is ever observed

> _Note: this issue was identified against the code base at commit `c881da5cb0823dd475f55728bd23fcf8f15093db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateSubnets

## Description
Cause 1 of 1: the Network Firewall last-subnet DisassociateSubnets scenario produces no observable response at all — the check process outlives the 60 s replay budget and is killed, so the emulator serves neither the refusal, nor the unchanged-mapping read, nor the positive control.
Failing check: network-firewall.disassociate-last-subnet-rejected

AWS: Smithy com.amazonaws.networkfirewall#DisassociateSubnets takes FirewallArn/FirewallName, the required SubnetIds (AzSubnets) and an optional UpdateToken (pattern ^([0-9a-f]{8})-([0-9a-f]{4}-){3}([0-9a-f]{12})$), and models InvalidRequestException, InvalidOperationException, InvalidTokenException, ResourceNotFoundException and ThrottlingException (client, HTTP 400) plus InternalServerError (500). The last-mapping invariant itself is recorded behavior only: a DisassociateSubnets that would leave a firewall with ZERO subnet mappings is refused with HTTP 400, Error.Code "InvalidRequestException" and the message "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]" — fixed text `availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [` … `]`, with the only variable part being the bracketed SubnetIds entry copied verbatim from the request. The refusal is inert (DescribeFirewall still reports that mapping), and once AssociateSubnets has mapped a second subnet in another Availability Zone, disassociating the first succeeds and leaves only the second mapped. Every surrounding call the scenario needs (CreateVpc + the vpc_available waiter, DescribeAvailabilityZones, CreateSubnet, CreateFirewallPolicy, CreateFirewall, DescribeFirewall, AssociateSubnets, and the teardown's UpdateFirewallDeleteProtection / DeleteFirewall / DescribeFirewall-until-ResourceNotFoundException / DeleteFirewallPolicy / DeleteSubnet / DeleteVpc) reaches a terminal state on AWS well inside the budget.

Emulator: the replay reports "the check timed out: its process outlived its 60s budget and was killed" — no HTTP status, no error code, no error message, no SubnetMappings read, no positive control. Whether the invariant is enforced cannot be observed at all because nothing is answered before the kill. The refusal logic is NOT the missing piece: the handler in the checkout already maps the LastMapping breach onto InvalidRequestException with crate::state::last_mapping_message, so the defect is a convergence loop that never terminates rather than a missing rejection. Hypothesis (the process is killed before any assertion runs, so neither the model nor the replay output names the stalling call): one of the scenario's bounded-retry loops never reaches its terminal condition — a created VPC that never reports "available" to the waiter, a firewall whose PROVISIONING -> READY settle never lands, an AssociateSubnets/DisassociateSubnets firewall-endpoint hop to EC2 that never comes back, a DeleteFirewall after which DescribeFirewall keeps answering instead of ResourceNotFoundException (polled up to 90 times at 5 s), a DeleteFirewallPolicy that keeps answering InvalidOperationException while the deleted firewall's association drains (retried up to 300 s), or a DeleteSubnet/DeleteVpc stuck on DependencyViolation because a disassociated subnet's firewall endpoint was never deleted in EC2 (retried up to 180 s each). Any single one of those consumes the whole budget.

Why: a client never learns that stripping a firewall's only subnet mapping is refused — a firewall left with zero mappings has no endpoint and inspects nothing — and worse, every caller of this lifecycle hangs instead of being answered: any workflow or CI suite that creates a firewall, changes its subnet mappings and tears it down never completes against the emulator, it is killed by whatever budget wraps it rather than passing or failing.

Fix: the Network Firewall DisassociateSubnets handler together with the firewall-state convergence it shares with AssociateSubnets, CreateFirewall, DeleteFirewall and DeleteFirewallPolicy, the firewall-endpoint hop into EC2 those share, and the EC2 VPC/subnet lifecycle this scenario's setup and teardown depend on — every one of those transitions must reach its terminal state promptly so the scenario completes within the budget, while the last-mapping request is refused with InvalidRequestException carrying AWS's message with the request's subnet id in the `parameter: [...]` suffix and SubnetMappings is left intact.

Already-filed context: this check is NOT marked ALREADY FILED or OWNED in the replay report, so it carries no owning replay key and is filed here on that basis. Open issues with near-identical titles describe the same stall and should be closed together with this one: 20261217T175624Z, 20261218T142323Z, 20261220T172219Z, 20261220T192857Z, 20261220T234710Z, 20261221T013754Z, 20261221T093720Z, 20261221T174524Z, 20261221T230343Z, 20261222T003708Z, 20261222T024130Z, 20261222T074608Z and 20261222T103303Z (all -network-firewall-…-disassociatesubnets-…). The resolved 20261217T110035Z-network-firewall-the-last-subnet-disassociatesubnets-scenario-never.md and 20261217T031954Z-network-firewall-2-net-new-causes-listfirewallpoliciesv2-refuses.md claimed this scenario; the check still reaches no verdict, and because no refusal or non-2xx is observed at all there is nothing to reopen on a refusal basis.

Traces: network-firewall.disassociate-last-subnet-rejected. Handler consulted in the checkout: services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/disassociate_subnets.rs (lines 185-288 — the LastMapping arm at lines 334-338 already builds the InvalidRequestException) and services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/state/firewall_endpoints.rs (the EC2 endpoint create/remove hop at lines 18-44).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving: 38/52 overall, 73.1%; network-firewall 25/28, 3 failed — the other network-firewall failure listed is marked OWNED by an existing issue).

[mismatch] network-firewall.disassociate-last-subnet-rejected
Harness error: "the check timed out: its process outlived its 60s budget and was killed".

What the check issues before it is killed (from the replayed check source):
  ec2.create_vpc(CidrBlock="10.88.0.0/16") + get_waiter("vpc_available").wait(VpcIds=[vpc], WaiterConfig={"Delay": 2, "MaxAttempts": 300})
  ec2.describe_availability_zones(Filters=[{"Name": "state", "Values": ["available"]}]) -> first AZ
  ec2.create_subnet(VpcId=vpc, CidrBlock="10.88.1.0/24", AvailabilityZone=az)
  nfw.create_firewall_policy(FirewallPolicy={"StatelessDefaultActions": ["aws:forward_to_sfe"], "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"]})
  nfw.create_firewall(FirewallPolicyArn=policy, VpcId=vpc, SubnetMappings=[{"SubnetId": subnet}], DeleteProtection=False, SubnetChangeProtection=False, FirewallPolicyChangeProtection=False)
  nfw.describe_firewall(FirewallArn=arn)                            # for the UpdateToken
  nfw.disassociate_subnets(FirewallArn=arn, SubnetIds=[subnet])     # the asserted call
  nfw.describe_firewall(...)                                        # effect-absent read
  ec2.create_subnet(CidrBlock="10.88.2.0/24", AvailabilityZone=<second AZ>) ; nfw.associate_subnets(...) ; nfw.disassociate_subnets(FirewallArn=arn, SubnetIds=[subnet]) ; nfw.describe_firewall(...)   # positive control

Expected (AWS): HTTP 400, Error.Code="InvalidRequestException", Error.Message="availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<the only subnet id>]" — the quoted text is fixed and the bracketed id is the request's SubnetIds entry. DescribeFirewall then still reports exactly that one mapping. Positive control: with 10.88.2.0/24 associated in a second available AZ, DisassociateSubnets of the first subnet returns 200 and DescribeFirewall reports only the second subnet mapped. Teardown completes.

Actual (emulator): the process is killed at the 60 s budget before any assertion runs — no status, no error code, no error message, no SubnetMappings, no positive control. The suite records the failure with no observed response whatsoever, so the stall is upstream of the assertion rather than a wrong answer.

Code consulted in the checkout: services/.../src/ops/disassociate_subnets.rs shows the last-mapping refusal is implemented (Breach::LastMapping -> InvalidRequestException with state::last_mapping_message), and services/.../src/state/firewall_endpoints.rs performs CreateVpcEndpoint/DeleteVpcEndpoint hops into EC2 on every association change — i.e. the remaining failure mode is non-convergence of the firewall/endpoint/VPC lifecycle this scenario drives, not a missing rejection.

## Steps to Reproduce
1. git_clone the repository and boot the emulator built from it.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and observe [mismatch] network-firewall.disassociate-last-subnet-rejected: "the check timed out: its process outlived its 60s budget and was killed".
3. By hand against the emulator, timing EVERY call so the non-converging one is identified:
   a. ec2 CreateVpc CidrBlock=10.88.0.0/16, then poll DescribeVpcs until State=="available" (the check's vpc_available waiter).
   b. ec2 DescribeAvailabilityZones(Filters=[{Name: state, Values: [available]}]); take the first AZ.
   c. ec2 CreateSubnet VpcId=<vpc>, CidrBlock=10.88.1.0/24, AvailabilityZone=<az>.
   d. network-firewall CreateFirewallPolicy FirewallPolicy={"StatelessDefaultActions": ["aws:forward_to_sfe"], "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"]}.
   e. network-firewall CreateFirewall FirewallPolicyArn=<policy arn>, VpcId=<vpc>, SubnetMappings=[{SubnetId: <subnet>}]; then DescribeFirewall for the UpdateToken (and confirm the firewall settles to READY instead of staying PROVISIONING).
   f. network-firewall DisassociateSubnets(FirewallArn=<arn>, SubnetIds=[<that one subnet>]) — expect HTTP 400 InvalidRequestException "availability zone subnet(s) cannot be removed as firewall must have at least one subnet mapping, parameter: [<subnet id>]"; then DescribeFirewall and expect the mapping still present.
   g. Positive control: CreateSubnet 10.88.2.0/24 in a second available AZ, AssociateSubnets it, DisassociateSubnets the first subnet, DescribeFirewall — expect only the second subnet mapped, and confirm the firewall endpoint the first subnet carried is deleted in EC2 (DescribeVpcEndpoints).
   h. Teardown: UpdateFirewallDeleteProtection(false), DeleteFirewall, then DescribeFirewall repeatedly until it answers ResourceNotFoundException; DeleteFirewallPolicy (retrying while it answers InvalidOperationException); DeleteSubnet x2 and DeleteVpc (retrying while they answer DependencyViolation).
   Any step in (a), (e), (g) or (h) that never reaches its terminal state is the stall consuming the 60 s budget.
4. Re-replay network-firewall.disassociate-last-subnet-rejected and require it to reach a verdict inside the budget, with the refusal, the inert effect and the positive control all observed.
