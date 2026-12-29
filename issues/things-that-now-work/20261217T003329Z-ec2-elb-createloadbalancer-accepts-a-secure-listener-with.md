Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elb.classic-secure-listener-without-certificate-rejected-and-subnet-untouched ec2__elb.register-instance-from-another-vpc-with-classic-load-balancer-rejected ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service
Issue-Key: ec2__elb.classic-secure-listener-without-certificate-rejected-and-subnet-untouched|_refused#20|AssertionError|raise AssertionError(f"the request was accepted although it should be refused: {answer!r}")
Issue-Key: ec2__elb.register-instance-from-another-vpc-with-classic-load-balancer-rejected|_refused#17|AssertionError|raise AssertionError(f"the call was accepted although it should be refused: {answer!r}")
Issue-Key: ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance|run#20|AssertionError|assert first_dns.startswith(f"internal-{name.lower()}-"), f"the internal load balancer DNS name {first_dns!r} lacks its name"
Issue-Key: ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service|_until#27|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ec2__elb: CreateLoadBalancer accepts a secure listener with no certificate, RegisterInstancesWithLoadBalancer accepts a foreign-VPC instance, the published DNSName is a bare host:port, and a registered instance never reaches InService (4 causes)

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
4 net-new causes in the ELB Classic (elasticloadbalancing) emulator, all seen from the ec2__elb cross-service checks. None of the four failing checks is marked ALREADY FILED or OWNED in this replay report. Causes 3 and 4 are the same faults an open elb-service issue reports from OTHER recorded keys (20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md, 20261114T111813Z-elb-2-net-new-causes-no-classic-elb.md); those issues do not carry these two checks' keys, so they are named here rather than relied on.

Cause 1 of 4: CreateLoadBalancer accepts an HTTPS (or SSL) listener that names no SSLCertificateId and creates the load balancer, instead of refusing the request. Failing check: ec2__elb.classic-secure-listener-without-certificate-rejected-and-subnet-untouched.
AWS: Smithy (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): CreateLoadBalancer input CreateAccessPointInput {LoadBalancerName required, Listeners required, Subnets, SecurityGroups, Scheme, Tags}, output CreateAccessPointOutput {DNSName}; Listener carries SSLCertificateId and the operation models CertificateNotFoundException -> CertificateNotFound (400) alongside the query protocol's common ValidationError (400). A Classic listener whose Protocol is HTTPS or SSL is a secure listener and REQUIRES a server certificate: the recording shows AWS refusing both the HTTPS:443->HTTP:80 and the SSL:8443->TCP:8080 request with HTTP 400, Error.Code 'ValidationError' and the fixed message "Secure Listeners need to specify a SSLCertificateId" (the whole sentence is fixed text — nothing in it comes from the request), and nothing is created: a following DescribeLoadBalancers on the name answers LoadBalancerNotFound "There is no ACTIVE Load Balancer named '<name>'" and the named subnet gains no network interface. Reference: https://docs.aws.amazon.com/elasticloadbalancing/latest/classic/elb-create-https-ssl-load-balancer.html
Emulator: the HTTPS-listener CreateLoadBalancer answers HTTP 200 with a DNSName, so the load balancer is created; the check fails with "the request was accepted although it should be refused: {'DNSName': ..., 'HTTPStatusCode': 200}". The two later legs of the same cause (the identical SSL refusal, and the CertificateNotFound "Server Certificate not found for the key: <arn>" refusal for a listener naming an absent certificate) were never reached.
Why: a client gets a Classic load balancer with a secure listener and no certificate — a configuration AWS cannot build. TLS can never be terminated on it, the mistake is discovered only at connection time instead of at the API call, and resources (the balancer and its interfaces in the named subnet) are left behind in a state a real account would never hold; negative-path tests that assert the refusal pass silently against a created resource.
Fix: the listener validation of the CreateLoadBalancer handler — a Listener whose Protocol is HTTPS or SSL and whose SSLCertificateId is absent must be refused 400 ValidationError before any state is written.
Traces: check ec2__elb.classic-secure-listener-without-certificate-rejected-and-subnet-untouched.

Cause 2 of 4: RegisterInstancesWithLoadBalancer accepts an EC2 instance that lives in a different VPC from the load balancer. Failing check: ec2__elb.register-instance-from-another-vpc-with-classic-load-balancer-rejected.
AWS: Smithy: RegisterInstancesWithLoadBalancer input RegisterEndPointsInput {LoadBalancerName required, Instances required}, output RegisterEndPointsOutput {Instances}, modeled errors AccessPointNotFoundException -> LoadBalancerNotFound (400) and InvalidEndPointException -> InvalidInstance (400). A Classic load balancer in a VPC may only register instances of that same VPC: the recording shows AWS refusing with HTTP 400, Error.Code 'InvalidInstance' and the message "EC2 instance <instance-id> is not in the same VPC as ELB." — the fixed text is "EC2 instance " / " is not in the same VPC as ELB." and the only variable part is the instance id from the request. The refused instance keeps running, and a subsequent register of a same-VPC instance succeeds and is the only entry DescribeLoadBalancers lists.
Emulator: the call answers HTTP 200 with {'Instances': [{'InstanceId': 'i-...'}]}, i.e. the foreign-VPC instance is registered; the check fails with "the call was accepted although it should be refused".
Why: a client can attach backends that are not reachable from the load balancer's network and gets no signal at all — the misconfiguration surfaces only as traffic that never arrives. Code that relies on InvalidInstance to detect a cross-VPC mistake sees success, and the balancer's registered set is one AWS would never hold.
Fix: the instance validation of the RegisterInstancesWithLoadBalancer handler — resolve each instance id's VPC and refuse 400 InvalidInstance when it differs from the load balancer's VPC, before the registration is stored.
Traces: check ec2__elb.register-instance-from-another-vpc-with-classic-load-balancer-rejected.

Cause 3 of 4: the address CreateLoadBalancer publishes is a bare <host>:<port> authority of the emulator's own rather than the load balancer's name-derived DNS name, so an internal-scheme balancer publishes no 'internal-' prefix and no name at all. Failing check: ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance.
AWS: Smithy: CreateLoadBalancer output CreateAccessPointOutput {DNSName: string}, the same value DescribeLoadBalancers reports on LoadBalancerDescription, and the only address a Classic client is given. Its form is a resolvable HOST name with NO embedded port, derived from the load balancer's own name: '<lb-name>-<id>.<region>.elb.amazonaws.com' for an internet-facing balancer and 'internal-<lb-name>-<id>.<region>.elb.amazonaws.com' for Scheme='internal' — the leading 'internal-' literal, the load balancer's name in lower case and the region label are the fixed, request/state-derived parts; the <id> digits and the parent suffix are per-environment values and are not the requirement.
Emulator: DNSName comes back as '127.0.0.1:<port>' — a bare loopback authority with a port embedded and no 'internal-' prefix and no load balancer name; the check fails with "the internal load balancer DNS name '127.0.0.1:<port>' lacks its name".
Why: the published value is not usable as AWS documents it — it cannot be put in a Host header, a DNS record or a Route 53 alias, and a client cannot tell an internal balancer from an internet-facing one (the 'internal-' prefix is the documented signal). Ports and hosts differ per environment; what breaks a client here is that the value is not a host name and does not encode the balancer's name or scheme.
Fix: the published-address construction in the CreateLoadBalancer handler and the identical projection in DescribeLoadBalancers / the stored load balancer endpoint — the published DNSName must be a resolvable, name- and scheme-derived host served AT the endpoint the emulator is reached on, with no port in the string.
Traces: check ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance. Same fault reported from other recorded keys by the open issues 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md (Cause 2) and 20261114T111813Z-elb-2-net-new-causes-no-classic-elb.md, neither of which owns this check.

Cause 4 of 4: a registered, running instance never reports State='InService' from DescribeInstanceHealth. Failing check: ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service.
AWS: Smithy: DescribeInstanceHealth output DescribeEndPointStateOutput {InstanceStates: list<InstanceState>} with InstanceState {InstanceId, State 'InService|OutOfService|Unknown', ReasonCode 'ELB|Instance|N/A', Description}. Once a registered backend passes HealthyThreshold consecutive probes of the configured health-check Target, its member reads State='InService' with ReasonCode='N/A' and Description='N/A' — those strings are AWS's fixed text and only InstanceId comes from the request.
Emulator: the member stays State='OutOfService' for the whole poll; the check fails with "the instance launched from the template InService not reached ...; last read 'OutOfService'". The emulator cannot satisfy the predicate at all because nothing of it listens on the port the listener forwards to, so every probe fails and HealthyThreshold is never met.
Why: a client cannot distinguish a healthy backend from a failed one, and everything gated on InService — a deploy or launch-template rollout that waits for its instance to be in service, a canary gate, any traffic through the balancer — blocks until its own timeout.
Fix: the health-check evaluation feeding the per-load-balancer instance-health state the DescribeInstanceHealth handler reads, together with the data plane's connection to the selected instance (a registered backend must be able to pass its probes and report InService/'N/A'/'N/A').
Traces: check ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service. Same fault reported from other recorded keys by the open issues 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md (Cause 1), 20261114T111813Z-elb-2-net-new-causes-no-classic-elb.md and 20261111T150347Z-elasticloadbalancing-elb-classic-describeinstancehealth-never-reports-outofservice-for-an.md, none of which owns this check.

## Evidence
Per-service pass rate this replay: ec2__elb 1/5 (20%), 4 failed. All four failures, quoted from the report:

  #### [mismatch] ec2__elb.classic-secure-listener-without-certificate-rejected-and-subnet-untouched
  AssertionError: the request was accepted although it should be refused: {'DNSName': '127.0.0.1:42589', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: ('ValidationError', 'Secure Listeners need to specify a SSLCertificateId') for CreateLoadBalancer(LoadBalancerName=<name>, Listeners=[{Protocol: 'HTTPS', LoadBalancerPort: 443, InstanceProtocol: 'HTTP', InstancePort: 80}], Subnets=[<subnet>], SecurityGroups=[<sg>], Scheme='internal'), and identically for {Protocol: 'SSL', LoadBalancerPort: 8443, InstanceProtocol: 'TCP', InstancePort: 8080}.

  #### [mismatch] ec2__elb.register-instance-from-another-vpc-with-classic-load-balancer-rejected
  AssertionError: the call was accepted although it should be refused: {'Instances': [{'InstanceId': 'i-02949f4f7a0f52784'}], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: ('InvalidInstance', 'EC2 instance <away-instance-id> is not in the same VPC as ELB.') for RegisterInstancesWithLoadBalancer(LoadBalancerName=<lb in VPC A>, Instances=[{InstanceId: <instance in VPC B>}]).

  #### [mismatch] ec2__elb.deleting-classic-load-balancer-deregisters-its-still-running-instance
  AssertionError: the internal load balancer DNS name '127.0.0.1:41065' lacks its name
  Expected: the DNSName of a Scheme='internal' load balancer starts with 'internal-<lb-name lowercased>-' and is a host name with no embedded port.

  #### [mismatch] ec2__elb.launch-template-redelete-rejected-while-its-instance-stays-in-service
  AssertionError: the instance launched from the template InService not reached within 5s; last read 'OutOfService'
  Expected: DescribeInstanceHealth reports State='InService' (ReasonCode 'N/A', Description 'N/A') for the registered running instance.

Model evidence (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): CreateLoadBalancer {LoadBalancerName required, Listeners required, ...} -> {DNSName}, errors CertificateNotFound 400 / InvalidConfigurationRequest 409 / InvalidSubnet 400 / UnsupportedProtocol 400; RegisterInstancesWithLoadBalancer -> {Instances}, errors LoadBalancerNotFound 400 / InvalidInstance 400; DescribeInstanceHealth -> {InstanceStates: [{InstanceId, State, ReasonCode, Description}]}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), ec2__elb checks.
2. Cause 1: create a VPC, a subnet and a security group, then call CreateLoadBalancer(LoadBalancerName=<name>, Listeners=[{Protocol:'HTTPS', LoadBalancerPort:443, InstanceProtocol:'HTTP', InstancePort:80}], Subnets=[<subnet>], SecurityGroups=[<sg>], Scheme='internal') with NO SSLCertificateId. Observe HTTP 200 and a DNSName. Repeat with Protocol 'SSL' (8443 -> TCP 8080).
   Expected after a fix: both are refused HTTP 400 ValidationError "Secure Listeners need to specify a SSLCertificateId", nothing is created (DescribeLoadBalancers answers LoadBalancerNotFound "There is no ACTIVE Load Balancer named '<name>'") and the subnet gains no interface; a listener naming a non-existent certificate is refused CertificateNotFound "Server Certificate not found for the key: <arn>" instead.
3. Cause 2: create two VPCs with one subnet each, launch one instance in each, create an internal Classic load balancer in VPC A's subnet, then call RegisterInstancesWithLoadBalancer(LoadBalancerName=<lb>, Instances=[{InstanceId: <instance in VPC B>}]). Observe HTTP 200 registering the foreign instance.
   Expected after a fix: HTTP 400 InvalidInstance "EC2 instance <id> is not in the same VPC as ELB.", the instance keeps running, and only the same-VPC instance can be registered.
4. Cause 3: call CreateLoadBalancer(..., Scheme='internal') and read DNSName (also from DescribeLoadBalancers). Observe a bare '127.0.0.1:<port>' authority.
   Expected after a fix: a resolvable host name with no port, starting with 'internal-<lb-name lowercased>-' and carrying the region label, served at the endpoint the emulator is reached on.
5. Cause 4: launch an instance from a launch template, RegisterInstancesWithLoadBalancer, then poll DescribeInstanceHealth(LoadBalancerName=<lb>, Instances=[{InstanceId:<id>}]). Observe State stays 'OutOfService'.
   Expected after a fix: State='InService', ReasonCode='N/A', Description='N/A' once the backend passes HealthyThreshold consecutive probes.
