Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.gateway-target-group-failover-modes-set-apart-rejected ec2__elbv2.gateway-target-group-network-stickiness-type-rejected ec2__elbv2.instance-target-naming-an-availability-zone-rejected ec2__elbv2.internal-alb-dns-answers-exactly-its-one-interface-address-per-zone ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered ec2__elbv2.gateway-target-answering-health-port-turns-healthy-while-silent-address-stays-unhealthy ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected ec2__elbv2.reachability-path-to-a-deleted-load-balancer-interface-reports-no-source-or-destination ec2__elbv2.removing-the-host-region-from-an-endpoint-service-rejected
Issue-Key: ec2__elbv2.gateway-target-group-failover-modes-set-apart-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ec2__elbv2.gateway-target-group-network-stickiness-type-rejected|run#12|AssertionError|assert got == want, f"source_ip stickiness gave {got!r}, expected {want!r}"
Issue-Key: ec2__elbv2.instance-target-naming-an-availability-zone-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the registration to be refused, but it succeeded: {result!r}")
Issue-Key: ec2__elbv2.internal-alb-dns-answers-exactly-its-one-interface-address-per-zone|run#29|AssertionError|assert dns_name.lower().startswith("internal-"), f"internal ALB DNS name is {dns_name!r}"
Issue-Key: ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered|run#24|AssertionError|assert dns_name.startswith(f"{name}-"), (
Issue-Key: ec2__elbv2.gateway-target-answering-health-port-turns-healthy-while-silent-address-stays-unhealthy|run#35|AssertionError|assert silent["TargetHealth"].get("Reason") == "Target.Timeout", (
Issue-Key: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected|run#26|AssertionError|assert refused == ("InvalidParameterValue", _NOT_A_DESTINATION), (
Issue-Key: ec2__elbv2.reachability-path-to-a-deleted-load-balancer-interface-reports-no-source-or-destination|run#38|AssertionError|assert (dead["Status"], dead.get("NetworkPathFound"), codes) == (
Issue-Key: ec2__elbv2.removing-the-host-region-from-an-endpoint-service-rejected|run#23|AssertionError|assert regions == [ctx.region], f"a new service supports {regions!r}, not only its host"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ec2__elbv2: 8 net-new causes — GENEVE target-group validation, instance-target AZ override accepted, DNSName published as host:port, reachability analysis and endpoint-service region handling

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyTargetGroupAttributes

## Description
Eight independent root causes across the EC2/ELBv2 boundary.

Cause 1 of 8: mismatched GENEVE failover modes are accepted.
  AWS:      Smithy: ModifyTargetGroupAttributes models InvalidConfigurationRequestException; the recording shows AWS refusing a Gateway Load Balancer target group whose 'target_failover.on_deregistration' and 'target_failover.on_unhealthy' are set to different values with code ValidationError and the message "Target group attribute keys 'target_failover.on_unhealthy' and 'target_failover.on_deregistration' must both be set to the same value for this target group" — the two attribute key names are the variable parts, the rest is fixed — leaving the pair at its current values.
  Emulator: returns HTTP 200 and stores the mismatched pair (on_deregistration 'rebalance', on_unhealthy 'no_rebalance').
  Why:      an invalid GLB target group is persisted; the caller believes a failover policy is in force that AWS would never accept.
  Fix:      ModifyTargetGroupAttributes validation for GENEVE target groups.
  Traces:   ec2__elbv2.gateway-target-group-failover-modes-set-apart-rejected

Cause 2 of 8: an unsupported GENEVE stickiness type is refused with the wrong code and message.
  AWS:      recorded behavior only. Setting stickiness.type to 'source_ip' on a GENEVE target group is refused with code ValidationError and the message "'source_ip' must be one of [source_ip_dest_ip_proto, source_ip_dest_ip]" — the submitted value is the variable part, the allowed-value list and its order are fixed.
  Emulator: refuses with code InvalidConfigurationRequest and the message "Stickiness type 'source_ip' is not supported for target groups with the GENEVE protocol".
  Why:      both the error code and the message differ, so a client branching on the code mis-handles a validation failure, and the message does not tell the caller what the allowed values are.
  Fix:      ModifyTargetGroupAttributes stickiness validation for GENEVE — classification and message template.
  Traces:   ec2__elbv2.gateway-target-group-network-stickiness-type-rejected

Cause 3 of 8: an instance target that overrides its Availability Zone is accepted.
  AWS:      Smithy: RegisterTargets models InvalidTargetException; the recording shows AWS refusing an instance-type target submitted with AvailabilityZone with code ValidationError and the message 'If the target type is instance, you cannot override the Availability Zone' (entirely fixed text), leaving DescribeTargetHealth empty.
  Emulator: returns HTTP 200 and registers the target.
  Why:      an illegal registration is persisted; the caller's zone override is silently honoured in state where AWS forbids it.
  Fix:      RegisterTargets validation — reject AvailabilityZone when the group's TargetType is 'instance'.
  Traces:   ec2__elbv2.instance-target-naming-an-availability-zone-rejected

Cause 4 of 8: DNSName is published as a loopback host:port, not a regional hostname.
  AWS:      Smithy: CreateLoadBalancer/DescribeLoadBalancers output LoadBalancers[].DNSName. AWS publishes a bare DNS host: an internal ALB resolves to exactly its one network-interface address per enabled zone under 'internal-<name>-<id>.<region>.elb.amazonaws.com', and an NLB's name begins with its load balancer Name. The name/id/region come from the request and state; being a bare host with no port, and beginning with the balancer's Name, are the requirements.
  Emulator: DNSName reads '127.0.0.1:41413' / '127.0.0.1:33857' — a socket endpoint, not a host, and it does not begin with the balancer's Name.
  Why:      DNS-level behaviour (per-zone A records, zone withdrawal when no healthy target exists) cannot be observed, and every consumer treating DNSName as a hostname fails. Open issue 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md covers related checks but does not carry these replay keys.
  Fix:      the load-balancer state that mints DNSName and the DNS answers derived from it; keep the served socket address separate from the published name.
  Traces:   ec2__elbv2.internal-alb-dns-answers-exactly-its-one-interface-address-per-zone, ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered

Cause 5 of 8: a health-check failure against a silent address is reported with the wrong Reason.
  AWS:      recorded behavior only. A GENEVE target address that never answers on the health port reports TargetHealth.Reason 'Target.Timeout' (the probe timed out), distinct from 'Target.FailedHealthChecks' (the target answered, but not acceptably).
  Emulator: reports {'State': 'unhealthy', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'}.
  Why:      the Reason is how a client distinguishes an unreachable target from a failing one; collapsing the two misroutes every diagnostic built on it.
  Fix:      the health-check evaluator's reason classification (timeout vs. failed response).
  Traces:   ec2__elbv2.gateway-target-answering-health-port-turns-healthy-while-silent-address-stays-unhealthy

Cause 6 of 8: the reachability-analyzer refusal for a load-balancer destination has the wrong message.
  AWS:      recorded behavior only. CreateNetworkInsightsPath naming a load balancer ARN as Destination is refused with code InvalidParameterValue and the message 'loadbalancer is not a valid resource type for a path destination. Retry the request using one of the following destination types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]' — the offending resource type is the variable part, the rest including the list and its order is fixed.
  Emulator: refuses with the right code but the message '<full-arn> is not a supported Destination type. Supported Destination types include: [instance, network-interface, ...]' — it echoes the whole ARN instead of the resource type and uses different fixed text.
  Why:      the message is a requirement; it also leaks the full ARN where AWS names only the type.
  Fix:      the CreateNetworkInsightsPath destination validation message template.
  Traces:   ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected

Cause 7 of 8: analysing a path to a released load-balancer interface reports a failed analysis.
  AWS:      recorded behavior only. When the destination network interface has been released, the path analysis completes and reports no source or destination rather than failing.
  Emulator: the analysis reads ('failed', None, [], None) — status 'failed' with nothing to report.
  Why:      a caller diagnosing a deleted balancer gets an analyzer error instead of the documented 'nothing there' answer, so the diagnosis is impossible.
  Fix:      the StartNetworkInsightsAnalysis handler's treatment of a released destination interface.
  Traces:   ec2__elbv2.reachability-path-to-a-deleted-load-balancer-interface-reports-no-source-or-destination

Cause 8 of 8: a new VPC endpoint service reports an empty SupportedRegions and accepts removing its host region.
  AWS:      recorded behavior only. A newly created endpoint service configuration supports exactly its host region, and ModifyVpcEndpointServiceConfiguration removing that host region is refused.
  Emulator: a new service reports supported regions [] (none at all), so the host region is not there to be removed and the refusal never occurs.
  Why:      region scoping of PrivateLink endpoint services is unmodelled; a client reading SupportedRegions sees an empty list and a client removing the host region gets a success it must never get.
  Fix:      the CreateVpcEndpointServiceConfiguration state (seed SupportedRegions with the host region) and the ModifyVpcEndpointServiceConfiguration validation that guards it.
  Traces:   ec2__elbv2.removing-the-host-region-from-an-endpoint-service-rejected

## Evidence
Cause 1: ModifyTargetGroupAttributes(on_deregistration='rebalance', on_unhealthy='no_rebalance') -> HTTP 200 echoing both; expected ('ValidationError', "Target group attribute keys 'target_failover.on_unhealthy' and 'target_failover.on_deregistration' must both be set to the same value for this target group").
Cause 2: got ('InvalidConfigurationRequest', "Stickiness type 'source_ip' is not supported for target groups with the GENEVE protocol"); expected ('ValidationError', "'source_ip' must be one of [source_ip_dest_ip_proto, source_ip_dest_ip]").
Cause 3: RegisterTargets(Targets=[{Id: i-..., AvailabilityZone: us-west-2a}]) -> HTTP 200; expected ('ValidationError', 'If the target type is instance, you cannot override the Availability Zone').
Cause 4: 'AssertionError: internal ALB DNS name is \'127.0.0.1:41413\''; 'AssertionError: balancer DNS name \'127.0.0.1:33857\' does not start with its name \'sim2real-xsvc-nz-c0779d36ea34\''.
Cause 5: 'AssertionError: silent address health is {\'State\': \'unhealthy\', \'Reason\': \'Target.FailedHealthChecks\', \'Description\': \'Health checks failed\'}, expected reason Target.Timeout'.
Cause 6: got ('InvalidParameterValue', 'arn:aws:elasticloadbalancing:...:loadbalancer/app/... is not a supported Destination type. Supported Destination types include: [...]'); expected ('InvalidParameterValue', 'loadbalancer is not a valid resource type for a path destination. Retry the request using one of the following destination types: [instance, network-interface, internet-gateway, vpn-gateway, vpc-endpoint, vpc-endpoint-service, vpc-peering-connection, transit-gateway, transit-gateway-attachment]').
Cause 7: 'AssertionError: the path to the released interface analysed as (\'failed\', None, [], None)'.
Cause 8: 'AssertionError: a new service supports [], not only its host'.

## Steps to Reproduce
Replay the ec2__elbv2 checks in trace_ids. Minimal repros: (1) create a GENEVE target group and ModifyTargetGroupAttributes with the two target_failover keys set to different values; (2) the same group with stickiness.type='source_ip'; (3) create an instance target group and RegisterTargets with Id + AvailabilityZone; (4) CreateLoadBalancer (internal ALB, and an NLB) and read DNSName; (5) register a GENEVE target address that never answers the health port and read DescribeTargetHealth Reason; (6) CreateNetworkInsightsPath with a load balancer ARN as Destination; (7) delete the balancer, then StartNetworkInsightsAnalysis on the path to its released interface; (8) CreateVpcEndpointServiceConfiguration and read SupportedRegions, then try to remove the host region.
