Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.internal-alb-dns-answers-exactly-its-one-interface-address-per-zone ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered
Issue-Key: ec2__elbv2.internal-alb-dns-answers-exactly-its-one-interface-address-per-zone|run#29|AssertionError|assert dns_name.lower().startswith("internal-"), f"internal ALB DNS name is {dns_name!r}"
Issue-Key: ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered|run#24|AssertionError|assert dns_name.startswith(f"{name}-"), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 4ea51bb52efdecffae4571af88e51f80dd37753d

# ec2__elbv2: a load balancer's DNSName is published as a bare "127.0.0.1:<port>" authority, so neither the internal- prefix nor the name-derived label AWS publishes is present

> _Note: this issue was identified against the code base at commit `4ea51bb52efdecffae4571af88e51f80dd37753d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: CreateLoadBalancer (and the DescribeLoadBalancers read-back) returns a socket authority in DNSName instead of a DNS host name.

AWS: Smithy: LoadBalancer.DNSName — "The public DNS name of the load balancer." It is a DNS host name with no port. Its shape is fixed by the load balancer's own identity: the leftmost label begins with the LoadBalancerName, and an internal-scheme load balancer's name is additionally prefixed `internal-`; the remaining labels are the Region-qualified elb zone. Concretely an internal ALB is published as `internal-<name>-<id>.<region>.elb.amazonaws.com` and a Network Load Balancer as `<name>-<id>.elb.<region>.amazonaws.com`. The `<id>` and the Region labels vary per load balancer and per environment; what is required is that DNSName is a host name, that it carries no port, that its first label starts with the LoadBalancerName the caller supplied, and that an internal scheme adds the `internal-` prefix.
Emulator: DNSName is a bare host:port authority — the replay shows '127.0.0.1:36943' for an internal ALB and '127.0.0.1:46233' for an NLB created with Name 'sim2real-xsvc-nz-2babcba689d0'. It carries neither the `internal-` prefix nor any label derived from the load balancer's name, and it is not a resolvable name at all.
Why: every client that uses DNSName as a name rather than as an endpoint breaks: it cannot be put in a Route 53 alias or CNAME, it cannot be resolved to the load balancer's per-zone interface addresses, and a client that distinguishes an internal from an internet-facing balancer by the `internal-` prefix misclassifies it. Both failing checks stop at the very first DNSName assertion, so everything they were written to verify downstream (one requester-managed interface per enabled zone, and the zonal name omitting a zone with no healthy target) is never exercised.
Fix: the DNSName the CreateLoadBalancer handler mints and the serializer/state that DescribeLoadBalancers reads it back from — the published name must be derived from LoadBalancerName, Scheme and Region, and the host:port the emulator actually listens on must not be what is returned to the caller.
Related open issues that look similar but do not carry these replay keys (the report did not mark these checks OWNED by them): 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md, 20261222T034940Z-elbv2-2-net-new-causes-a-deregistered-target.md, 20261226T162314Z-elbv2-2-net-new-causes-createloadbalancer-and-describeloadbalancers.md. This issue names them so a fixer can close them together, but these two checks must be re-replayed for this one.
Traces: ec2__elbv2.internal-alb-dns-answers-exactly-its-one-interface-address-per-zone, ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered.

## Evidence
AssertionError: internal ALB DNS name is '127.0.0.1:36943' — the check asserts dns_name.lower().startswith("internal-") on the DNSName of an internal-scheme Application Load Balancer.
AssertionError: balancer DNS name '127.0.0.1:46233' does not start with its name 'sim2real-xsvc-nz-2babcba689d0' — the check asserts dns_name.startswith(f"{name}-") on the DNSName of a Network Load Balancer created with that Name.
Expected: a DNS host name with no port whose first label starts with the supplied LoadBalancerName (prefixed `internal-` for an internal scheme), e.g. internal-<name>-<id>.<region>.elb.amazonaws.com / <name>-<id>.elb.<region>.amazonaws.com.

## Steps to Reproduce
1. CreateLoadBalancer(Name=<name>, Type=application, Scheme=internal, Subnets=[two subnets in two zones], SecurityGroups=[sg]) and read LoadBalancers[0].DNSName.
2. Observe a host:port authority instead of a DNS host name, with no `internal-` prefix and no label derived from <name>.
3. Repeat with Type=network and observe the same host:port authority.
4. DescribeLoadBalancers on the ARN returns the same value.
