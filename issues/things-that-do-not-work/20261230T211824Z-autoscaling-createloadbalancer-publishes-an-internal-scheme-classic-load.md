Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers|_internal_clb#5|AssertionError|assert dns.lower().startswith(f"internal-{name}".lower()), f"CreateLoadBalancer returned DNS name {dns!r}"
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: a747ee1fcead925e30affd3d83dd634165077996

# autoscaling: CreateLoadBalancer publishes an internal-scheme Classic load balancer's DNSName as a bare "<host>:<port>" authority, blocking the DescribeLoadBalancers MaxRecords pagination check

> _Note: this issue was identified against the code base at commit `a747ee1fcead925e30affd3d83dd634165077996`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
1 net-new cause. The failing check is marked neither ALREADY FILED nor OWNED in this replay report, so no open issue gates it.

Cause 1 of 1: CreateLoadBalancer(Scheme='internal') returns a DNSName that is a bare "<host>:<port>" authority of the emulator's own serving socket, so neither the literal 'internal-' prefix AWS gives an internal-scheme Classic load balancer nor the load balancer's own name label appears in it, and the value carries an embedded port where AWS publishes a resolvable host name. Failing check: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers.
AWS: Smithy (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): CreateLoadBalancer input CreateAccessPointInput {LoadBalancerName required (AccessPointName), Listeners required, AvailabilityZones, Subnets, SecurityGroups, Scheme (LoadBalancerScheme), Tags}; output CreateAccessPointOutput {DNSName}; DescribeLoadBalancers projects the same DNSName on each LoadBalancerDescription. For Scheme='internal' AWS publishes a DNSName of the form internal-<LoadBalancerName>-<id>.<region>.elb.amazonaws.com: the fixed text is the literal 'internal-' prefix and the trailing '.elb.amazonaws.com' labels; the variable parts are the LoadBalancerName taken from the request (lower-cased) and a generated <id>, plus the region. The whole value is a host name — it never contains a port. (The per-run host and port digits in the quoted failure are environment values and are not themselves the requirement; the missing 'internal-<name>-' prefix and the embedded port are.)
Emulator: CreateLoadBalancer(LoadBalancerName=<name>, Scheme='internal', Subnets=[<subnet>], Listeners=[{Protocol TCP, LoadBalancerPort 80, InstanceProtocol TCP, InstancePort 80}], Tags=[...]) answered 200 with DNSName='127.0.0.1:35405' — a single label with a port, no 'internal-' prefix and no label derived from the requested name. The check asserts only AWS's mandated prefix and fails with "AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:35405'".
Why: a client cannot tell an internal-scheme balancer from an internet-facing one, which is precisely what the 'internal-' prefix exists for, and cannot tell which balancer a published name belongs to. Anything that stores or resolves the published name (a VPC-internal consumer, a Route 53 alias/CNAME target, a Host header, a config file) receives a value that is neither resolvable nor scheme-identifying, and one carrying a port fails on the string itself wherever a bare host name is required.
Also unreached because of this cause (fidelity unknown, not asserted by this replay): the whole point of this check — autoscaling DescribeLoadBalancers paging the two Classic balancers attached to a group. Smithy (com.amazonaws.autoscaling#AutoScaling) DescribeLoadBalancers takes MaxRecords/NextToken and returns LoadBalancers + NextToken; with MaxRecords=1 over two attached balancers AWS returns one entry plus a non-empty NextToken on the first page, the other entry and NO NextToken on the second, with no repeats, and the unpaged read returns both with no NextToken. None of that was exercised.
Fix: the published-address construction in the Classic ELB CreateLoadBalancer handler and the identical projection in its DescribeLoadBalancers/stored load-balancer endpoint — an internal-scheme balancer must publish 'internal-' + the request's LoadBalancerName (lower-cased) + '-' + a generated id followed by the region and 'elb' labels, with no embedded port, while still being served at the endpoint the emulator is reached on.
Traces: check autoscaling.describe-load-balancers-pages-attached-classic-load-balancers (fails on the first DNSName read, before the ASG is created, so the pagination assertions never run). Code: services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/ (CreateLoadBalancer handler and the load-balancer endpoint it stores/projects). Open issues reporting the same published-address fault for OTHER services' checks, none of which carries this check's replay key: 20261230T194155Z-ec2-elb-an-internal-scheme-classic-load-balancer.md (ec2__elb), 20261210T211237Z-elasticloadbalancing-describeloadbalancers-dnsname-is-a-host-port-pair.md, 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md, 20261226T211341Z-ec2-elbv2-a-load-balancer-s-dnsname-is.md, 20261222T140655Z-elbv2-route53-an-internal-load-balancer-s-dnsname.md.

## Evidence
Per-service pass rate this replay: autoscaling 336/347 (97%), 11 failed; the other ten failures are marked OWNED by open issues and are skipped here. The surviving failure, quoted from the report:

  #### [mismatch] autoscaling.describe-load-balancers-pages-attached-classic-load-balancers
  File "check_autoscaling_describe_load_balancers_pages_attached_classic_load_balancers.py", line 124, in run
    names = sorted([_internal_clb(ctx, elb, subnet), _internal_clb(ctx, elb, subnet)])
  File "check_autoscaling_describe_load_balancers_pages_attached_classic_load_balancers.py", line 93, in _internal_clb
    assert dns.lower().startswith(f"internal-{name}".lower()), f"CreateLoadBalancer returned DNS name {dns!r}"
  AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:35405'

Expected (AWS): CreateLoadBalancer(LoadBalancerName=<name>, Scheme='internal', Subnets=[<subnet>], Listeners=[{Protocol:'TCP', LoadBalancerPort:80, InstanceProtocol:'TCP', InstancePort:80}], Tags=[...]) returns 200 with DNSName starting with the literal 'internal-' followed by the request's LoadBalancerName lower-cased and '-', continuing with a generated id and the <region>.elb.amazonaws.com labels, and containing no port.
Actual (emulator): 200 with DNSName='127.0.0.1:35405' — one label, an embedded port, no 'internal-' prefix, no name-derived label.
Unreached because of this cause (fidelity unknown, not asserted): the unpaged autoscaling DescribeLoadBalancers(AutoScalingGroupName=<group>) listing both attached balancers with no NextToken; DescribeLoadBalancers(MaxRecords=1) returning exactly one LoadBalancerName plus a non-empty string NextToken; the follow-up page with that NextToken returning the other name, repeating nothing, and carrying no NextToken.
Model evidence: elasticloadbalancing CreateLoadBalancer -> CreateAccessPointOutput {DNSName}; input member Scheme targets LoadBalancerScheme; modeled errors include InvalidScheme 400, InvalidSubnet 400, SubnetNotFound 400, DuplicateLoadBalancerName 400. autoscaling DescribeLoadBalancers is the paginated read under test (MaxRecords/NextToken -> LoadBalancers/NextToken).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), autoscaling checks.
2. Create a VPC (10.96.0.0/16) and one subnet (10.96.16.0/24) in an available zone.
3. Call elb CreateLoadBalancer(LoadBalancerName=<name>, Scheme='internal', Subnets=[<subnet>], Listeners=[{Protocol:'TCP', LoadBalancerPort:80, InstanceProtocol:'TCP', InstancePort:80}], Tags=[{Key:'sim2real',Value:<check>}]) and read DNSName.
4. Observe DNSName is a bare '<host>:<port>' authority: it does not start with 'internal-<name-lower>', has no region or 'elb' label, and carries a port.
5. Expected after a fix: DNSName starts with 'internal-' + the request's LoadBalancerName lower-cased + '-', is a host name with no embedded port, and is projected identically by DescribeLoadBalancers. Then create a launch template and an ASG with LoadBalancerNames=[both names] and confirm autoscaling DescribeLoadBalancers(AutoScalingGroupName=<group>) returns both with no NextToken, and that MaxRecords=1 pages one entry at a time with a NextToken on the first page only.
