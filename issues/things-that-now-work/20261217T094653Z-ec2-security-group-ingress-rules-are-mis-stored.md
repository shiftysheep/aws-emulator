Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-security-group-ingress-icmp-type-and-code-validation
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-security-group-ingress-icmp-type-and-code-validation ec2-security-group-ingress-port-bounds-by-protocol ec2-security-group-ingress-protocol-cidr-and-duplicate-validation ec2-security-group-reserved-name-length-and-charset-refusals
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AuthorizeSecurityGroupIngress|2xx->4xx|$.AuthorizeSecurityGroupIngressResponse
Issue-Key: ec2|AuthorizeSecurityGroupIngress|2xx->4xx|status
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeSecurityGroups|2xx->2xx|$.DescribeSecurityGroupsResponse.securityGroupInfo.item.ipPermissions.item[*]
Issue-Key: ec2|DescribeSecurityGroups|2xx->2xx|$.DescribeSecurityGroupsResponse.securityGroupInfo.item.ipPermissions.item
Issue-Key: ec2|CreateSecurityGroup|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateSecurityGroup|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261212T160736Z-ec2-eni-ipv6-lifecycle-instance-public-dns-name.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 security-group ingress rules are mis-stored and their refusals mis-coded

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AuthorizeSecurityGroupIngress

## Description
7 causes. Ingress authorizations that AWS accepts are refused, the rules that are stored do not match what was authorized, and two CreateSecurityGroup refusals carry the wrong code or wording.

Cause 1 of 7: AuthorizeSecurityGroupIngress refuses a legal icmpv6/type-code rule.
  AWS: 200 with return 'true' and securityGroupRuleSet.item echoing ipProtocol 'icmpv6' with the submitted fromPort/toPort (ICMP type/code) and cidrIpv6.
  Emulator: 400, no AuthorizeSecurityGroupIngressResponse.
  Why: ICMP type/code and protocol-number rules cannot be authorized at all.
  Fix: AuthorizeSecurityGroupIngress port/protocol validation.
  Traces: ec2-security-group-ingress-icmp-type-and-code-validation#task#5

Cause 2 of 7: the one-ended port-range refusal.
  AWS: 400 InvalidParameterValue, 'Invalid value for portRange. Must specify both from and to ports with ICMPv6.'
  Emulator: 400 InvalidPermission.Malformed, 'ipPermissions.1 carries one end of a port range: fromPort and toPort are given together or not at all'.
  Why: wrong code and emulator-authored wording.
  Fix: that refusal in AuthorizeSecurityGroupIngress.
  Traces: ec2-security-group-ingress-icmp-type-and-code-validation#task#7

Cause 3 of 7: DescribeSecurityGroups returns the wrong permission after the icmpv6 authorization.
  AWS: ipPermissions.item[0] is the icmpv6 rule with its ipv6Ranges.
  Emulator: an icmp rule with an ipRanges entry — a rule the fixture never authorized.
  Fix: the security-group rule state.
  Traces: ec2-security-group-ingress-icmp-type-and-code-validation#task#13

Cause 4 of 7: DescribeSecurityGroups mis-stores protocol and port-range per rule.
  AWS: separate permissions for ipProtocol '-1' and '50' with no port range, each carrying its own CIDR list, plus the icmpv6 rule.
  Emulator: udp/tcp permissions with fromPort/toPort '-1' and only the first CIDR; the icmpv6 permission is missing entirely.
  Why: the effective rule set a client reads back is not the one it authorized.
  Fix: the security-group rule state and its grouping by protocol.
  Traces: ec2-security-group-ingress-port-bounds-by-protocol#task#14

Cause 5 of 7: DescribeSecurityGroups does not merge an authorization that duplicates an existing rule's CIDR.
  AWS: one permission for tcp/80 carrying both the IPv4 and IPv6 range.
  Emulator: two permissions, the second being the duplicate authorization kept separately.
  Fix: the rule-merge step in AuthorizeSecurityGroupIngress.
  Traces: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#12

Cause 6 of 7: CreateSecurityGroup with a reserved name.
  AWS: 400 InvalidParameterValue, 'Cannot use reserved security group name: <name>'.
  Emulator: 400 InvalidGroup.Duplicate, "The security group '<name>' already exists for VPC '<vpcId>'" — it treats the reserved name as a duplicate.
  Why: the client is told to pick a different name for the wrong reason.
  Fix: the reserved-name check in CreateSecurityGroup.
  Traces: ec2-security-group-reserved-name-length-and-charset-refusals#task#4

Cause 7 of 7: CreateSecurityGroup name-length refusal wording.
  AWS: 'Value (<name>) for parameter GroupName is invalid. Length exceeds maximum of 255.'
  Emulator: 'Value (<name>) for parameter groupName is invalid. Group name accepts at most 255 characters'.
  Why: the parameter is named in the wire casing and the sentence is the emulator's.
  Fix: the CreateSecurityGroup length refusal.
  Traces: ec2-security-group-reserved-name-length-and-charset-refusals#task#7

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 7 mismatch clusters). Representative: fixture ec2-security-group-ingress-icmp-type-and-code-validation step task#5 — expected 200 with securityGroupRuleSet.item {ipProtocol 'icmpv6', fromPort '255', toPort '0', cidrIpv6 ...}; actual 400 with no AuthorizeSecurityGroupIngressResponse. task#13 of the same fixture reads back an icmp/10.0.1.0-24 rule in its place.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. AuthorizeSecurityGroupIngress with an icmpv6 type/code rule and with protocol numbers -1 and 50, then DescribeSecurityGroups, and compare the stored permissions; CreateSecurityGroup with the name 'Default' and with a 256-character name and compare the refusals.
