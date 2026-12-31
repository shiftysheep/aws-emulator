Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance
Issue-Key: ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance|run#20|AssertionError|assert first_dns.startswith(f"internal-{name.lower()}-"), f"the internal load balancer DNS name {first_dns!r} lacks its name"
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: 669d4c5bd84e19e3ab9f93624a01c89a48068c9d

# ec2__elb: an internal-scheme Classic load balancer's DNSName carries no 'internal-' prefix and no name label — it is published as a bare "<host>:<port>" authority

> _Note: this issue was identified against the code base at commit `669d4c5bd84e19e3ab9f93624a01c89a48068c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
1 net-new cause. The failing check is not marked ALREADY FILED or OWNED in this replay report, so no existing issue gates it.

Cause 1 of 1: CreateLoadBalancer(Scheme='internal') publishes a DNSName that is a bare "<host>:<port>" authority, so neither the 'internal-' prefix AWS gives an internal-scheme Classic load balancer nor the load balancer's own name appears in it. Failing check: ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance.
AWS: Smithy (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): CreateLoadBalancer input CreateAccessPointInput {LoadBalancerName required, Listeners required, Subnets, SecurityGroups, Scheme (LoadBalancerScheme), Tags}, output CreateAccessPointOutput {DNSName}; DescribeLoadBalancers projects the same DNSName. For Scheme='internal' the published name is of the form internal-<LoadBalancerName>-<id>.<region>.elb.amazonaws.com — the fixed text is the literal 'internal-' prefix, the variable parts are the load balancer name taken from the request (lower-cased) and the generated <id> digits; the whole value is a resolvable DNS host name with no embedded port. The same shape is published again when a load balancer of the same name is re-created after a delete (only the <id> differs).
Emulator: DNSName for an internal-scheme load balancer is returned as a host:port authority of the emulator's own serving socket. The check asserts only the AWS-mandated prefix and fails with "AssertionError: the internal load balancer DNS name '127.0.0.1:34313' lacks its name" (the host and port digits are per-run values; publishing an authority with a port and no 'internal-<name>-' prefix is the defect). Because the assertion is the first thing the scenario does after CreateLoadBalancer, everything downstream of it in the check — that deleting the load balancer leaves the registered instance 'running', that DescribeLoadBalancers then refuses with LoadBalancerNotFound "There is no ACTIVE Load Balancer named '<name>'", that the deleted balancer's network interfaces leave the VPC, and that a re-created balancer of the same name starts with no registrations or instance health — is never exercised and its fidelity is unknown.
Why: a client cannot tell an internal load balancer from an internet-facing one, which is exactly what the 'internal-' prefix is for, and cannot tell which load balancer a published name belongs to. A VPC-internal consumer, a Route 53 alias or CNAME target, a Host header or any configuration that stores the balancer's DNS name is handed a value that is neither resolvable nor scheme-identifying, and a value with a port embedded in it fails on the string itself wherever a host name is required.
Fix: the published-address construction in the CreateLoadBalancer handler and the identical projection in DescribeLoadBalancers / the stored load-balancer endpoint — an internal-scheme balancer must publish 'internal-' + the request's LoadBalancerName (lower-cased) + '-' + a generated id, followed by the region and 'elb' labels, with no embedded port, served at the endpoint the emulator is reached on.
Traces: check ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance (assertion at the first DNSName read; the second read of a re-created balancer is unreached). Code: services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/src/ops/create_load_balancer.rs, src/ops/describe_load_balancers.rs, src/state/load_balancer_endpoint.rs. Open issues reporting the same fault for ELBv2 (not this Classic check): 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md, 20261226T211341Z-ec2-elbv2-a-load-balancer-s-dnsname-is.md; the Classic published-address issue 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md owns only its own six internet-facing data-plane checks.

## Evidence
Per-service pass rate this replay: ec2__elb 3/5 (60%), 2 failed; the other failure is marked OWNED by 20261226T001448Z-ec2-elb-deletelaunchtemplate-by-name-for-a-deleted.md and is skipped here. The remaining failure, quoted verbatim from the report:

  #### [mismatch] ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance
  File "check_ec2__elb_deleting_classic_load_balancer_deregisters_its_still_running_instance.py", line 162, in run
    assert first_dns.startswith(f"internal-{name.lower()}-"), f"the internal load balancer DNS name {first_dns!r} lacks its name"
  AssertionError: the internal load balancer DNS name '127.0.0.1:34313' lacks its name

Expected (AWS): CreateLoadBalancer(LoadBalancerName=<name>, Scheme='internal', Subnets=[<subnet>], SecurityGroups=[<sg>], Listeners=[{Protocol: TCP, LoadBalancerPort: 80, InstanceProtocol: TCP, InstancePort: 80}]) returns a DNSName beginning with the literal 'internal-' followed by the request's LoadBalancerName lower-cased and '-', continuing with a generated id and the <region>.elb.amazonaws.com labels, and containing no port.
Actual (emulator): DNSName = '127.0.0.1:34313' — one label, a port, no 'internal-' prefix, no name label (the host and port digits are per-run values; the missing prefix and the embedded port are the requirement violated).
Unreached because of this cause (fidelity unknown, not asserted): the instance staying 'running' after DeleteLoadBalancer, the LoadBalancerNotFound refusal "There is no ACTIVE Load Balancer named '<name>'" from DescribeLoadBalancers, the deleted balancer's interfaces leaving the VPC, and a re-created same-named balancer reading empty Instances and empty InstanceStates.
Model evidence: CreateLoadBalancer -> CreateAccessPointOutput {DNSName}, input member Scheme targets LoadBalancerScheme; errors include InvalidScheme 400, InvalidSubnet 400, SubnetNotFound 400, DuplicateLoadBalancerName 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), ec2__elb checks.
2. Create a VPC with one subnet and a security group, launch one t3.micro instance into the subnet.
3. Call CreateLoadBalancer(LoadBalancerName=<name>, Scheme='internal', Subnets=[<subnet>], SecurityGroups=[<sg>], Listeners=[{Protocol: 'TCP', LoadBalancerPort: 80, InstanceProtocol: 'TCP', InstancePort: 80}], Tags=[...]) and read DNSName.
4. Observe DNSName is a bare '<host>:<port>' authority: it does not start with 'internal-<name-lower>-', has no region or 'elb' label, and carries a port.
5. Expected after a fix: DNSName starts with 'internal-' + the request's LoadBalancerName lower-cased + '-', is a resolvable host name with no embedded port, and DescribeLoadBalancers reports the identical value; deleting and re-creating the same-named internal balancer publishes the same shape again (only the generated id differs).
