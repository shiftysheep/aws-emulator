Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected
Issue-Key: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected|run#26|AssertionError|assert refused == ("InvalidParameterValue", _NOT_A_DESTINATION), (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: b522b390b3e919458bc4575430b9d7de77e6b682

# ec2__elbv2: CreateNetworkInsightsPath refuses a load-balancer ARN destination with emulator-authored wording (echoes the whole ARN, "is not a supported Destination type")

> _Note: this issue was identified against the code base at commit `b522b390b3e919458bc4575430b9d7de77e6b682`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInsightsPath

## Description
Cause 1 of 1: the refusal message for an unsupported path endpoint is emulator-authored wording, not AWS's sentence (failing check: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected).

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) models CreateNetworkInsightsPath with Source (required, NetworkInsightsResourceId), Destination (NetworkInsightsResourceId) and no modeled error shapes, so the refusal of an endpoint whose resource type Reachability Analyzer does not accept is a service-common error: recorded behavior is HTTP 400 with the EC2 error envelope, Error.Code 'InvalidParameterValue' and the message "<resource-type> is not a valid resource type for a path destination. Retry the request using one of the following destination types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]". Fixed text of that template: " is not a valid resource type for a path destination. Retry the request using one of the following destination types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]"; the single variable part is the RESOURCE TYPE parsed out of the value passed in Destination (for an ELBv2 ARN, 'loadbalancer'), not the value itself. The code 'InvalidParameterValue' is what the emulator already returns and is correct.

Emulator: the same call is refused HTTP 400 'InvalidParameterValue' but with the message "<the whole Destination value> is not a supported Destination type. Supported Destination types include: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]" — a sentence of its own ('is not a supported Destination type' / 'Supported Destination types include:' instead of 'is not a valid resource type for a path destination' / 'Retry the request using one of the following destination types:'), and it interpolates the full ARN that was submitted where AWS names only the resource type extracted from it.

Why: the status, error code and message text are all part of the contract. A client (or a conformance test, or a CLI user reading the error) that matches, logs or displays AWS's sentence does not recognise this refusal, and the message leaks the caller's whole ARN into text where AWS prints a bare resource-type token, so even a substring match on 'is not a valid resource type' fails.

Fix: the CreateNetworkInsightsPath handler's endpoint validation in the ec2 service crate — when Source/Destination names a resource type outside the supported set, derive the resource type from the submitted id/ARN and emit InvalidParameterValue with AWS's template '{resource-type} is not a valid resource type for a path destination. Retry the request using one of the following destination types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]'. The rest of this scenario (tag-filtered DescribeNetworkInsightsPaths, the accepted control path to the load balancer's ENI) now passes, so only the message formatting remains.

Related but NOT covering this cause: open issue 20261226T104743Z-ec2-elbv2-4-net-new-causes-describenetworkinsightspaths-refuses.md lists this same check id, but its Cause 1 is the DescribeNetworkInsightsPaths 'tag:<key>' filter refusal (InvalidFilter) that masked the rest of the scenario; that refusal no longer occurs and the check now reaches — and fails on — the CreateNetworkInsightsPath refusal text, which that issue's replay keys do not carry. The resolved issue 20261104T130156Z-ec2-network-insights-path-and-analysis-responses-diverge.md covered the '<path-id> does not exist' not-found wording and the missing sourceArn/destinationArn members, not this unsupported-destination-type refusal.

Traces: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected.

## Evidence
Expected (AWS): CreateNetworkInsightsPath(Source=<source eni>, Destination=<ALB ARN>, Protocol='tcp', DestinationPort=80) is refused HTTP 400 with ('InvalidParameterValue', 'loadbalancer is not a valid resource type for a path destination. Retry the request using one of the following destination types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]') — 'loadbalancer' being the resource type of the submitted ARN.

Actual (emulator), verbatim from the replay: AssertionError: a load balancer ARN as the destination was refused with ('InvalidParameterValue', 'arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/app/sim2real-ralb-3a3bc74e9bbf/d2fc6181ab48e622 is not a supported Destination type. Supported Destination types include: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]')

(The ARN, load-balancer name and account in that line are this run's values filling the template; the requirement is the sentence, with only the resource type of the submitted Destination as its variable part.) The code is right, the status is right, the supported-type list is right; the two sentences around it are the divergence. The refused path is correctly not stored.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateSecurityGroup in the run VPC; CreateLoadBalancer(Name=<n>, Type='application', Scheme='internal', Subnets=[two AZ subnets], SecurityGroups=[<sg>]) and wait for the load_balancer_available waiter.
3. Find the ELB-managed interface: DescribeNetworkInterfaces(Filters=[{Name:'description', Values:['ELB app/<name>/<id>']}]).
4. CreateNetworkInterface in that interface's subnet to use as the path source.
5. Control (passes): CreateNetworkInsightsPath(Source=<source eni>, Destination=<lb eni>, Protocol='tcp', DestinationPort=80) -> 200 with an nip- id echoing both endpoints.
6. CreateNetworkInsightsPath(Source=<source eni>, Destination=<the load balancer ARN from step 2>, Protocol='tcp', DestinationPort=80).
   -> AWS: 400 ('InvalidParameterValue', 'loadbalancer is not a valid resource type for a path destination. Retry the request using one of the following destination types: [...]').
   -> Emulator: 400 ('InvalidParameterValue', '<the full ARN> is not a supported Destination type. Supported Destination types include: [...]').
