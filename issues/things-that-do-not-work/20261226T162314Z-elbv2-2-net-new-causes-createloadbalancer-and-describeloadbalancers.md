Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-internal-alb-and-nlb-dns-name-forms
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-internal-alb-and-nlb-dns-name-forms elbv2-load-balancer-created-time-iso8601-utc-millis
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2|CreateLoadBalancer|2xx->2xx|$.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName
Issue-Key: elbv2|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: d5a35b1d40d36680523b53c6d383c9282042cca1

# elbv2: 2 net-new causes — CreateLoadBalancer and DescribeLoadBalancers publish DNSName in an unserved .elb.localhost zone

> _Note: this issue was identified against the code base at commit `d5a35b1d40d36680523b53c6d383c9282042cca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
2 causes, one shared fault: the DNS name this service publishes for a load balancer is minted under a parent zone the emulator does not answer on, on both the create path and the read-back path. A fixer must close BOTH before submitting.

Cause 1 of 2: CreateLoadBalancer publishes DNSName under `.elb.localhost` (fixture elbv2-internal-alb-and-nlb-dns-name-forms, step task#10).
AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer$DNSName, documented "The public DNS name of the load balancer". AWS returns a port-less, resolvable hostname in the regional ELB zone: `<lb-name>-<id>.<region>.elb.amazonaws.com`, prefixed `internal-` when and only when Scheme=internal. The load-balancer name comes from the request, the numeric id is generated and the region is environmental -- none of those three values is the requirement; the shape (the optional `internal-` prefix, the generated id suffix, the `<region>.elb.amazonaws.com` parent zone, no port, no scheme) is.
Emulator: the left-hand side is shaped correctly but the parent zone is `<region>.elb.localhost` -- a host the emulator is not reached on. Status 200 on both sides; DNSName is the only diverging member. Replay verdict: host_not_own.
Why: see Why under cause 2 -- identical consequence, raised at create time so the client never has a usable endpoint to begin with.
Fix: the CreateLoadBalancer handler's DNS-name minting for LoadBalancer.DNSName.
Traces: elbv2-internal-alb-and-nlb-dns-name-forms#task#10, plus #task#11 and elbv2-load-balancer-created-time-iso8601-utc-millis#task#10 in the same cluster.

Cause 2 of 2: DescribeLoadBalancers reads the same unserved name back (fixture elbv2-load-balancer-created-time-iso8601-utc-millis, step task#11).
AWS: same model member on the DescribeLoadBalancers output projection -- a describe returns exactly the hostname the create minted, `[internal-]<lb-name>-<id>.<region>.elb.amazonaws.com`.
Emulator: DescribeLoadBalancers reports `internal-<name>-<id>.us-west-2.elb.localhost`, the same `.elb.localhost` parent zone, again verdict host_not_own at HTTP 200.
Why: a client that did not keep the create response discovers the endpoint with DescribeLoadBalancers and then concatenates DNSName into a URL, resolves it, writes it into a Route 53 alias target or a CloudFormation output, or matches it against a certificate SAN. A `.elb.localhost` host resolves to nothing in the client's resolver and is served by nothing in the emulator, so the data plane is unreachable and any alias target derived from it is invalid. It also means create and describe agree only on a wrong value, so a client cannot detect the problem by cross-checking.
Fix: the DescribeLoadBalancers response projection for LoadBalancer.DNSName (and the stored state it reads, if the unserved name is persisted at create time rather than rendered per response).
Traces: elbv2-load-balancer-created-time-iso8601-utc-millis#task#11.

Related but NOT covering these: open issues 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md and 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md describe DNSName defects for elbv2, but neither carries the replay key for these two clusters, which the replay reports as unowned.

## Evidence
Cause 1 -- fixture elbv2-internal-alb-and-nlb-dns-name-forms, step task#10 (CreateLoadBalancer), HTTP 200 both sides. $.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.DNSName: expected 'internal-sim2real-probe-elbv2-dnsa-57b67d-1780011942.us-west-2.elb.amazonaws.com', actual 'internal-sim2real-probe-elbv2-dnsa-57b67d-8254425213.us-west-2.elb.localhost' (verdict host_not_own). Fixed text under test: the 'internal-' prefix and the '<region>.elb.amazonaws.com' parent zone; the name comes from the request and the numeric id is generated per run, so the id difference is not the finding. 3 steps in that cluster.

Cause 2 -- fixture elbv2-load-balancer-created-time-iso8601-utc-millis, step task#11 (DescribeLoadBalancers), HTTP 200 both sides. $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName: expected 'internal-sim2real-probe-elbv2-59878a6b-1259688946.us-west-2.elb.amazonaws.com', actual 'internal-sim2real-probe-elbv2-59878a6b-2448403996.us-west-2.elb.localhost' (verdict host_not_own).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST Action=CreateLoadBalancer&Version=2015-12-01&Name=<name>&Scheme=internal with Subnets.member.1=<subnet-id>; read CreateLoadBalancerResult.LoadBalancers.member.DNSName -- its parent zone is '<region>.elb.localhost' (cause 1).
3. POST Action=DescribeLoadBalancers&Version=2015-12-01&Names.member.1=<name>; read LoadBalancers.member.DNSName -- same '<region>.elb.localhost' parent zone (cause 2).
4. Attempt to connect to the published DNSName: the emulator answers nothing there.
5. Re-replay elbv2-internal-alb-and-nlb-dns-name-forms#task#10 and elbv2-load-balancer-created-time-iso8601-utc-millis#task#11 to confirm both causes.
