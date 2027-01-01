Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome
Issue-Key: cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome|run#9|AssertionError|assert created[:2] == (
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: f4c2f78c8cbff2c0c7467172311a282de996f6e6

# cloudtrail__network-firewall: CreateFirewall naming neither VpcId nor TransitGatewayId is refused with the wrong InvalidRequestException message

> _Note: this issue was identified against the code base at commit `f4c2f78c8cbff2c0c7467172311a282de996f6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewall

## Description
Cause 1 of 1: CreateFirewall's refusal of a request that names no VPC attachment carries a message that is not the one AWS words for that error class. Failing check: cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome.

AWS: Smithy (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json) models CreateFirewall with required FirewallName and FirewallPolicyArn only; VpcId (pattern ^vpc-[0-9a-f]+$) and TransitGatewayId (pattern ^tgw-[0-9a-z]+$) are BOTH optional members and are mutually exclusive attachment choices, and SubnetMappings is likewise optional. CreateFirewall declares InvalidRequestException (client, HTTP 400). Recorded behavior: a CreateFirewall that names a FirewallName and a FirewallPolicyArn but neither VpcId nor TransitGatewayId (and no SubnetMappings) is refused BEFORE anything is provisioned with HTTP 400, code InvalidRequestException and the message "You must provide either a VPC ID or a Transit Gateway ID, but not both. These parameters are mutually exclusive." That message is entirely fixed text — it interpolates nothing from the request or from state.

Emulator: the same call is refused with code InvalidRequestException but message "VpcId and SubnetMappings are both required to create a firewall." — different fixed text, and it names the wrong members (it demands SubnetMappings and ignores the TransitGatewayId attachment path entirely).

Why: a client that branches on the refusal text, or that surfaces it to an operator, is told the request is missing SubnetMappings and must supply a VPC, when AWS's contract is that exactly one of VpcId or TransitGatewayId must be supplied. Callers written against AWS — including the CloudTrail audit check, which asserts the caller-visible error of a deliberately refused create — mis-diagnose an otherwise well-formed request and retry down the wrong path. It also hides the transit-gateway attachment form from anyone reading the error.

Fix: the input validation of the CreateFirewall handler (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/create_firewall.rs) — the pre-provisioning attachment check must treat VpcId and TransitGatewayId as a mutually exclusive required pair and emit AWS's fixed message for that class, rather than a SubnetMappings-centric message.

Traces: cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome (assertion at check line 95; the CloudTrail event-history assertions of this check were never reached and are not known to diverge).

## Evidence
Expected (AWS): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "You must provide either a VPC ID or a Transit Gateway ID, but not both. These parameters are mutually exclusive." (all fixed text).
Actual (emulator): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "VpcId and SubnetMappings are both required to create a firewall."
Replay output: AssertionError: a create naming no VPC was answered ('InvalidRequestException', 'VpcId and SubnetMappings are both required to create a firewall.')

## Steps to Reproduce
1. Call network-firewall CreateFirewall with FirewallName=<any valid name>, FirewallPolicyArn=<an arn:aws:network-firewall:<region>:<account>:firewall-policy/<name>>, and NO VpcId, NO TransitGatewayId and NO SubnetMappings.
2. Observe the ClientError: code is InvalidRequestException but the message is "VpcId and SubnetMappings are both required to create a firewall." instead of AWS's "You must provide either a VPC ID or a Transit Gateway ID, but not both. These parameters are mutually exclusive."
3. Equivalent: replay check cloudtrail__network-firewall.firewall-create-list-delete-calls-are-audited-with-their-outcome.
