Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-create-load-balancer-tag-limit
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-create-load-balancer-tag-limit elbv2-load-balancer-explicit-ipv4-and-default-attributes-sent-read-back-and-not-found elbv2-load-balancer-tag-change-and-remove-last-then-not-found elbv2-nlb-subnet-mapping-private-ip-outside-subnet-cidr elbv2env-alb-create-provisioning-and-subnet-reconfig elbv2err-create-load-balancer-input-rejections elbv2err-nlb-elastic-ip-rejections
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|CreateLoadBalancer|2xx->2xx|$.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: d5a35b1d40d36680523b53c6d383c9282042cca1

# elasticloadbalancing CreateLoadBalancer publishes DNSName in an unserved .elb.localhost zone

> _Note: this issue was identified against the code base at commit `d5a35b1d40d36680523b53c6d383c9282042cca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
1 cause: the DNSName CreateLoadBalancer mints for a new load balancer is a host in a zone the emulator does not answer on, so the announced address is not the address the emulator is reached on.

Cause 1 of 1: CreateLoadBalancer publishes DNSName under `.elb.localhost` instead of the regional ELB DNS zone (fixture elbv2-create-load-balancer-tag-limit, step task#1).
AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer$DNSName, documented "The public DNS name of the load balancer" (query: shape LoadBalancer, member DNSName). CreateLoadBalancer returns a resolvable, port-less hostname in the regional ELB zone: `<lb-name>-<id>.<region>.elb.amazonaws.com` for an internet-facing load balancer and `internal-<lb-name>-<id>.<region>.elb.amazonaws.com` for Scheme=internal. The concrete load-balancer name, the generated numeric id and the region come from the request and the environment and are NOT the requirement; the SHAPE is -- the `internal-` prefix when and only when Scheme=internal, the generated id suffix, the `<region>.elb.amazonaws.com` parent zone, no port, no scheme. HTTP status is 200 and the only diverging member is DNSName.
Emulator: the response carries a correctly shaped left-hand side but the wrong parent zone -- `internal-<name>-<id>.us-west-2.elb.localhost` where the recording has `internal-<name>-<id>.us-west-2.elb.amazonaws.com`. The replay classifies this `host_not_own`: the emulator announces a host it is not reached on, so nothing resolves or connects at the name it just handed the client.
Why: every client treats DNSName as the load balancer's data-plane endpoint -- it concatenates it into a URL (`http://{DNSName}/`), resolves it, writes it into a Route 53 alias target or a CloudFormation output, or compares it against a certificate SAN. A `.elb.localhost` host resolves to nothing in the client's resolver and is served by nothing in the emulator, so the data plane is unreachable immediately after a successful create, and an alias target built from it is invalid.
Fix: the CreateLoadBalancer handler's DNS-name minting / response projection for LoadBalancer.DNSName -- derive the parent zone from the request's region as `<region>.elb.amazonaws.com` and keep the emulator's actually-served host:port out of this member, mapping that name onto the served listener internally.
Traces: elbv2-create-load-balancer-tag-limit#task#1 (representative); the same cluster also covers elbv2-load-balancer-explicit-ipv4-and-default-attributes-sent-read-back-and-not-found#task#4, elbv2-load-balancer-tag-change-and-remove-last-then-not-found#task#4, elbv2-nlb-subnet-mapping-private-ip-outside-subnet-cidr#task#1, elbv2env-alb-create-provisioning-and-subnet-reconfig#task#5, elbv2err-create-load-balancer-input-rejections#task#9, elbv2err-nlb-elastic-ip-rejections#task#6.

Related but NOT covering this: open issue 20261210T211237Z-elasticloadbalancing-describeloadbalancers-dnsname-is-a-host-port-pair.md owns the DescribeLoadBalancers host:port form for this service (and owns the DescribeLoadBalancers cluster in this same replay); it does not carry a replay key for CreateLoadBalancer, which is what this issue files.

## Evidence
Replay of fixture elbv2-create-load-balancer-tag-limit, step task#1 (CreateLoadBalancer), HTTP 200 on both sides. Diverging member: $.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName.
Expected (recorded AWS): 'internal-sim2real-probe-elbv2-lb-384e988c-1246550207.us-west-2.elb.amazonaws.com' -- fixed text: the 'internal-' prefix (Scheme=internal), the '-' separators, and the parent zone '<region>.elb.amazonaws.com'; variable text: the load-balancer name from the request and the generated numeric id.
Actual (emulator): 'internal-sim2real-probe-elbv2-lb-384e988c-6919699893.us-west-2.elb.localhost' -- parent zone is '.elb.localhost', a host the emulator does not serve (verdict host_not_own). The differing numeric id is a per-run value and is NOT part of the finding; the parent zone is.
7 further steps in the same cluster show the identical substitution.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST the ELBv2 awsQuery action Action=CreateLoadBalancer&Version=2015-12-01&Name=<name>&Scheme=internal with Subnets.member.1=<subnet-id>.
3. Read CreateLoadBalancerResult.LoadBalancers.member.DNSName: its parent zone is '<region>.elb.localhost' instead of '<region>.elb.amazonaws.com', and the emulator serves nothing at that host.
4. Re-replay the fixture step named in Issue-Step (elbv2-create-load-balancer-tag-limit#task#1) to confirm.
