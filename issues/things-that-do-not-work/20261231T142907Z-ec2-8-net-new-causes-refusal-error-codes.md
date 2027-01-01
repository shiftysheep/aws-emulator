Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.image-references-version-depth-above-ten-thousand-rejected ec2.instant-fleet-min-target-capacity-without-a-single-type-or-zone-rejected ec2.launch-template-versions-number-beside-an-alias-without-a-template-rejected ec2.create-application-status-check-reversed-status-code-range-rejected ec2.customer-gateway-accepts-an-ipv6-outside-address ec2.delete-customer-gateway-in-use-by-vpn-connection-rejected ec2.rdma-secondary-network-availability-zone-id-rejected ec2.vpn-connection-naming-both-gateway-kinds-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.image-references-version-depth-above-ten-thousand-rejected|run#11|AssertionError|assert got == (
Issue-Key: ec2.instant-fleet-min-target-capacity-without-a-single-type-or-zone-rejected|run#17|AssertionError|assert (code, message) == (
Issue-Key: ec2.launch-template-versions-number-beside-an-alias-without-a-template-rejected|run#11|AssertionError|assert (code, message) == ("InvalidParameterValue", _ALL_TEMPLATES_ONLY), (
Issue-Key: ec2.create-application-status-check-reversed-status-code-range-rejected|run#12|AssertionError|assert refused == expected, (
Issue-Key: ec2.customer-gateway-accepts-an-ipv6-outside-address|run#10|AssertionError|assert refused == (
Issue-Key: ec2.delete-customer-gateway-in-use-by-vpn-connection-rejected|run#14|AssertionError|assert got == (
Issue-Key: ec2.rdma-secondary-network-availability-zone-id-rejected|run#8|AssertionError|assert refused == (
Issue-Key: ec2.vpn-connection-naming-both-gateway-kinds-rejected|run#24|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# ec2: 8 net-new causes — refusal error codes and messages diverge from AWS on DescribeImageReferences, CreateFleet, DescribeLaunchTemplateVersions, CreateApplicationStatusCheck, CreateCustomerGateway, DeleteCustomerGateway, CreateSecondaryNetwork and CreateVpnConnection

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImageReferences

## Description
Eight net-new root causes, all in the EC2 emulator's refusal paths: the request is correctly refused, but the HTTP error code and/or the message text is not the one AWS returns. The EC2 Smithy model binds no operation-level errors to any of these operations (errors: [] on every one), so the error code and message are the wire contract a client sees, and the recorded AWS responses are the reference. Each cause is independent and must be closed separately.

Cause 1 of 8: DescribeImageReferences — a version-depth above the documented maximum is refused with the wrong message.
AWS: refuses the ResourceTypeOptions option 'version-depth' when its value exceeds 10000 with HTTP 400, code InvalidParameterValue and the message "The value for 'version-depth' isn't valid. It must be a single integer value between 1 and 10,000." Fixed text: "The value for '<option-name>' isn't valid. It must be a single integer value between 1 and 10,000."; the variable part is the option name taken from the request. Smithy: DescribeImageReferences.ResourceTypes -> ResourceTypeRequestList, errors: [] (recorded behavior supplies code and message).
Emulator: code InvalidParameterValue but the message "Value (10001) for parameter version-depth is invalid. Valid values are from 1 to 10000."
Why: a client that matches on AWS's wording (or shows it to an operator) sees a message AWS never emits, and the grouped-digit limit '10,000' that AWS prints is lost.
Fix: the DescribeImageReferences handler's validation of ResourceTypeOptions.
Traces: ec2.image-references-version-depth-above-ten-thousand-rejected.

Cause 2 of 8: CreateFleet — OnDemandOptions.MinTargetCapacity without SingleInstanceType or SingleAvailabilityZone is refused with the wrong message.
AWS: HTTP 400, code InvalidParameterCombination, message "The minimum target capacity is only available with single instance fleets or single AZ fleets." (fixed text, no variable part). Smithy: CreateFleet.OnDemandOptions -> OnDemandOptionsRequest (MinTargetCapacity, SingleInstanceType, SingleAvailabilityZone), errors: [].
Emulator: correct code InvalidParameterCombination with the message "At least one of the following must be specified: SingleAvailabilityZone | SingleInstanceType".
Why: the message is a generic 'one of' template rather than AWS's sentence, so operators and message-matching clients cannot recognise the documented condition.
Fix: CreateFleet's OnDemandOptions validation.
Traces: ec2.instant-fleet-min-target-capacity-without-a-single-type-or-zone-rejected.

Cause 3 of 8: DescribeLaunchTemplateVersions — a version number beside a $-alias with no launch template named is refused with the wrong message.
AWS: for Versions containing both an alias and a numeric version while neither LaunchTemplateId nor LaunchTemplateName is given, HTTP 400, code InvalidParameterValue and the long guidance message that names the CLI options in typographic quotes: "To describe the launch template data for all your launch templates, for \u2018--versions\u2019 specify \u2018$Latest\u2019, \u2018$Default\u2019, or both, and omit \u2018--launch-template-id\u2019, \u2018--launch-template-name\u2019, and version numbers. To describe the launch template data for a specific launch template, specify \u2018--launch-template-id\u2019 or \u2018--launch-template-name\u2019, and for \u2018--versions\u2019 specify one or more of the following values: \u2018$Latest\u2019, \u2018$Default\u2019, or one or more version numbers." The whole message is fixed text; nothing in it comes from the request.
Emulator: code InvalidParameterValue with "Invalid value '1' for launchTemplateVersion. You cannot specify numbers when describing all launch templates in your account. The valid values are $Latest and $Default."
Why: the emulator invents its own wording and quotes the rejected value, where AWS returns fixed guidance text; clients and operators relying on AWS's wording diverge.
Fix: the DescribeLaunchTemplateVersions handler's validation of Versions against LaunchTemplateId/LaunchTemplateName.
Traces: ec2.launch-template-versions-number-beside-an-alias-without-a-template-rejected.

Cause 4 of 8: CreateApplicationStatusCheck — a reversed StatusCodeMatcher range is refused with the wrong message.
AWS: HTTP 400, code InvalidParameterValue, message "Invalid value '<matcher>' for parameter StatusCodeMatcher. Range start must be less than end." Fixed text: "Invalid value '...' for parameter StatusCodeMatcher. Range start must be less than end."; the variable part is the matcher value from the request. Smithy: CreateApplicationStatusCheck.StatusCodeMatcher -> String, errors: [].
Emulator: code InvalidParameterValue, message "Invalid value '299-200' for statusCodeMatcher. For a range, the first value must be less than the second value." — the member is named in lowerCamel ('statusCodeMatcher' instead of 'parameter StatusCodeMatcher') and the explanatory sentence is reworded.
Why: a client parsing the refused member name out of the message reads a different member spelling than AWS emits.
Fix: CreateApplicationStatusCheck's StatusCodeMatcher validation.
Traces: ec2.create-application-status-check-reversed-status-code-range-rejected.

Cause 5 of 8: CreateCustomerGateway — an unusable IPv6 outside address is refused with the wrong message.
AWS: HTTP 400, code InvalidParameterValue, message "Value (<address>) for parameter ipAddress is invalid." Fixed text: "Value (...) for parameter ipAddress is invalid."; the variable part is the address from the request. Smithy: CreateCustomerGateway.IpAddress -> String, errors: [] — the model places no IPv4-only constraint on IpAddress, so the refusal is a per-address rule, not a family rule.
Emulator: code InvalidParameterValue, message "Invalid value '2001:db8::10' for ipAddress. It must be an IPv4 address" — a different template, and it asserts the member is IPv4-only, which AWS does not (a public IPv6 outside address is accepted by AWS; the same check goes on to create a gateway with one).
Why: callers are told IPv6 is categorically rejected, so IPv6 customer gateways look unsupported; the message also differs from AWS's template.
Fix: CreateCustomerGateway's IpAddress validation (reject the unusable address, not the address family) and its refusal message.
Traces: ec2.customer-gateway-accepts-an-ipv6-outside-address.

Cause 6 of 8: DeleteCustomerGateway — deleting a customer gateway a VPN connection still uses answers the wrong error code.
AWS: HTTP 400, code IncorrectState, message "The customer gateway is in use." (fixed text, no variable part); the gateway stays in state available. Smithy: DeleteCustomerGateway, errors: [].
Emulator: code DependencyViolation with "The customerGateway 'cgw-...' has dependencies and cannot be deleted."
Why: DependencyViolation and IncorrectState are different client branches — SDK retry/error handling and user code that keys on IncorrectState for in-use resources never fires.
Fix: DeleteCustomerGateway's in-use check and the error it raises.
Traces: ec2.delete-customer-gateway-in-use-by-vpn-connection-rejected.

Cause 7 of 8: CreateSecondaryNetwork — AvailabilityZoneId on an rdma network answers the wrong code and message.
AWS: HTTP 400, code InvalidParameterValue, message "The parameter: 'AvailabilityZoneId' is not supported for NetworkType: 'rdma'" — fixed text "The parameter: '<member>' is not supported for NetworkType: '<type>'" with the member name and the NetworkType value taken from the request; nothing is created. Smithy: CreateSecondaryNetwork.AvailabilityZoneId -> AvailabilityZoneId, NetworkType -> SecondaryNetworkType (enum, required), errors: [].
Emulator: code InvalidParameterCombination with "AvailabilityZoneId is not supported for rdma secondary networks".
Why: both the code and the template differ, so a client branching on InvalidParameterValue for unsupported-member refusals mis-handles the answer.
Fix: CreateSecondaryNetwork's NetworkType/zone validation.
Traces: ec2.rdma-secondary-network-availability-zone-id-rejected.

Cause 8 of 8: CreateVpnConnection — naming both VpnGatewayId and TransitGatewayId answers the wrong code and message.
AWS: HTTP 400, code InvalidParameterValue, message "The request must not contain both parameter vpnGatewayId and transitGatewayId" (fixed text; the member names are the lowerCamel wire names).
Emulator: code InvalidParameterCombination with "You must specify either VpnGatewayId or TransitGatewayId, but not both."
Why: the code is wrong (InvalidParameterCombination instead of InvalidParameterValue) and the message is reworded, so clients that distinguish the two codes take the wrong path.
Fix: CreateVpnConnection's gateway-parameter validation.
Traces: ec2.vpn-connection-naming-both-gateway-kinds-rejected.

## Evidence
Replayed behavioral checks, expected (AWS) vs actual (emulator):
1. DescribeImageReferences version-depth 10001 — expected ('InvalidParameterValue', "The value for 'version-depth' isn't valid. It must be a single integer value between 1 and 10,000."); got ('InvalidParameterValue', 'Value (10001) for parameter version-depth is invalid. Valid values are from 1 to 10000.').
2. CreateFleet OnDemandOptions={'MinTargetCapacity':1} — expected ('InvalidParameterCombination', 'The minimum target capacity is only available with single instance fleets or single AZ fleets.'); got ('InvalidParameterCombination', 'At least one of the following must be specified: SingleAvailabilityZone | SingleInstanceType').
3. DescribeLaunchTemplateVersions(Versions=['$Latest','1']) with no template — expected ('InvalidParameterValue', the fixed \u2018--versions\u2019/\u2018--launch-template-id\u2019 guidance text); got ('InvalidParameterValue', "Invalid value '1' for launchTemplateVersion. You cannot specify numbers when describing all launch templates in your account. The valid values are $Latest and $Default.").
4. CreateApplicationStatusCheck StatusCodeMatcher='299-200' — expected ('InvalidParameterValue', "Invalid value '299-200' for parameter StatusCodeMatcher. Range start must be less than end."); got ('InvalidParameterValue', "Invalid value '299-200' for statusCodeMatcher. For a range, the first value must be less than the second value.").
5. CreateCustomerGateway IpAddress='2001:db8::10' — expected ('InvalidParameterValue', 'Value (2001:db8::10) for parameter ipAddress is invalid.'); got ('InvalidParameterValue', "Invalid value '2001:db8::10' for ipAddress. It must be an IPv4 address").
6. DeleteCustomerGateway on a gateway used by a VPN connection — expected ('IncorrectState', 'The customer gateway is in use.'); got ('DependencyViolation', "The customerGateway 'cgw-0000002cf322a8c52' has dependencies and cannot be deleted.") (the id is this run's value, not part of the requirement).
7. CreateSecondaryNetwork(NetworkType='rdma', AvailabilityZoneId=...) — expected ('InvalidParameterValue', "The parameter: 'AvailabilityZoneId' is not supported for NetworkType: 'rdma'"); got ('InvalidParameterCombination', 'AvailabilityZoneId is not supported for rdma secondary networks').
8. CreateVpnConnection(VpnGatewayId=..., TransitGatewayId=...) — expected ('InvalidParameterValue', 'The request must not contain both parameter vpnGatewayId and transitGatewayId'); got ('InvalidParameterCombination', 'You must specify either VpnGatewayId or TransitGatewayId, but not both.').

## Steps to Reproduce
Boot the emulator and replay the behavioral suite, or drive each operation directly with an AWS SDK against the emulator:
1. CreateLaunchTemplate, then DescribeImageReferences(ImageIds=[ami], ResourceTypes=[{ResourceType:'ec2:LaunchTemplate', ResourceTypeOptions:[{OptionName:'version-depth', OptionValues:['10001']}]}]).
2. CreateFleet(Type='instant', TargetCapacitySpecification={TotalTargetCapacity:1, DefaultTargetCapacityType:'on-demand'}, OnDemandOptions={'MinTargetCapacity':1}).
3. DescribeLaunchTemplateVersions(Versions=['$Latest','1']) with no LaunchTemplateId/LaunchTemplateName.
4. CreateApplicationStatusCheck(Port=80, Protocol='http', Path='/', StatusCodeMatcher='299-200').
5. CreateCustomerGateway(Type='ipsec.1', BgpAsn=65030, IpAddress='2001:db8::10').
6. CreateCustomerGateway + CreateVpnGateway + CreateVpnConnection, then DeleteCustomerGateway on the gateway the connection uses.
7. CreateSecondaryNetwork(NetworkType='rdma', Ipv4CidrBlock=..., AvailabilityZoneId=<a zone id>).
8. CreateVpnConnection(Type='ipsec.1', CustomerGatewayId=..., VpnGatewayId=..., TransitGatewayId=...).
Compare the HTTP status, Error.Code and Error.Message of each refusal with the AWS values listed in the evidence.
