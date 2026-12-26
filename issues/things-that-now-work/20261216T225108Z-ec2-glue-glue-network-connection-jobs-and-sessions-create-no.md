Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs ec2__glue.security-group-delete-refused-while-network-job-interface-holds-it ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected ec2__glue.stopped-vpc-spark-connect-session-endpoint-rejected-and-its-interfaces-released ec2__glue.network-connection-job-runs-on-an-interface-in-its-subnet ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified
Issue-Key: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs|_poll#18|AssertionError|raise AssertionError(f"{what} did not settle within {budget_s:.0f}s; last {value!r}")
Issue-Key: ec2__glue.security-group-delete-refused-while-network-job-interface-holds-it|run#43|AssertionError|assert len(enis) == 1, f"EC2 lists {len(enis)} interface(s) in the subnet while the job runs"
Issue-Key: ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected|_poll#20|AssertionError|raise AssertionError(f"{what} did not settle within {budget_s:.0f}s; last {value!r}")
Issue-Key: ec2__glue.stopped-vpc-spark-connect-session-endpoint-rejected-and-its-interfaces-released|run#40|AssertionError|assert held, "EC2 lists no interface in the connection's subnet while the session is READY"
Issue-Key: ec2__glue.network-connection-job-runs-on-an-interface-in-its-subnet|run#32|AssertionError|raise AssertionError("a write under out/ from outside the VPC was accepted")
Issue-Key: ec2|DescribeVpcEndpointServices|InvalidServiceName
Issue-Key: ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified|run#34|AssertionError|assert recorded == {}, f"a refused test still recorded a validation result: {recorded!r}"
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.glue#AWSGlue
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Glue network-connection jobs and sessions create no elastic network interface in the VPC, and the Glue sessions VPC endpoint service is unknown

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Four causes where Glue's VPC attachment is absent from the emulator.

Cause 1 of 4 — a job or session on a NETWORK connection holds no ENI. AWS: while a Glue job run (or an interactive session) backed by a connection of type NETWORK is running, Glue places an elastic network interface in that connection's subnet with the connection's security groups attached — DescribeNetworkInterfaces lists it for as long as the run/session lives, DeleteSecurityGroup on a group that interface holds is refused with DependencyViolation, and the interfaces are RELEASED once the session is stopped. Emulator: EC2 lists zero interfaces in the connection's subnet at every point of the run or while the session is READY, so the interface never appears, the security group can be deleted while it is in use, and nothing is released because nothing was created. Why: a client that verifies its VPC wiring (subnet capacity, security-group dependencies, ENI quotas) sees an empty subnet and a security group it can delete out from under a running job — exactly the failure AWS prevents. Fix: create/attach and release the connection's network interfaces in the Glue job-run and session lifecycle, and surface them through EC2's interface state. Traces: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs, ec2__glue.security-group-delete-refused-while-network-job-interface-holds-it, ec2__glue.security-group-held-by-a-running-glue-job-interface-delete-rejected, ec2__glue.stopped-vpc-spark-connect-session-endpoint-rejected-and-its-interfaces-released.

Cause 2 of 4 — a bucket policy restricted to the connection's VPC does not refuse a write from outside it. AWS: with a bucket policy denying writes whose aws:SourceVpc is not the connection's VPC, the job (running on the ENI inside the VPC) can write under the prefix while the same PutObject issued from outside the VPC is refused with AccessDenied. Emulator: the outside write is ACCEPTED. Why: a client proving that its data can only be written from inside the VPC gets a false pass, and the isolation it believes it has does not exist. Fix: evaluate the aws:SourceVpc/aws:SourceVpce condition keys in the S3 policy evaluator (and attribute requests made from a Glue job on a network connection to that VPC). Traces: ec2__glue.network-connection-job-runs-on-an-interface-in-its-subnet.

Cause 3 of 4 — the Glue sessions VPC endpoint service does not exist. AWS: DescribeVpcEndpointServices knows the service name 'com.amazonaws.<region>.glue.sessions', and a Spark Connect session URL for a VPC session falls under that interface endpoint's private DNS name. Emulator: refuses with ClientError `InvalidServiceName` "The Vpc Endpoint Service 'com.amazonaws.us-west-2.glue.sessions' does not exist". Why: a client creating the interface endpoint its private Spark Connect sessions need cannot even discover the service, so the endpoint cannot be created. Fix: register the glue.sessions endpoint service in the EC2 VPC-endpoint-service catalog (and derive the session URL from its private DNS name). Traces: ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns.

Cause 4 of 4 — TestConnection on a NETWORK connection is accepted. AWS: TestConnection only applies to unified connections, so a connection of type NETWORK is refused and NO validation result is recorded against it. Emulator: the test is refused but a validation result {'Status': 'READY'} is still recorded on the connection. Why: a client reading the connection's last validation result believes the network connection was successfully tested when AWS never tested it. Fix: do not write a validation result on the refused path of the TestConnection handler. Traces: ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified.

## Evidence
Cause 1: ec2__glue.glue-job-on-a-network-connection-holds-an-interface-in-its-subnet-while-it-runs — "an interface in the connection subnet did not settle within ...; last []"; ec2__glue.security-group-delete-refused-while-network-job-interface-holds-it — "EC2 lists 0 interface(s) in the subnet while the job runs"; ec2__glue.stopped-vpc-spark-connect-session-endpoint-rejected-and-its-interfaces-released — "EC2 lists no interface in the connection's subnet while the session is READY".
Cause 2: ec2__glue.network-connection-job-runs-on-an-interface-in-its-subnet — "a write under out/ from outside the VPC was accepted".
Cause 3: ec2__glue.spark-connect-session-url-falls-under-the-sessions-interface-endpoint-private-dns — "An error occurred (InvalidServiceName) when calling the DescribeVpcEndpointServices operation: The Vpc Endpoint Service 'com.amazonaws.us-west-2.glue.sessions' does not exist".
Cause 4: ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified — "a refused test still recorded a validation result: {'Status': 'READY'}".

## Steps to Reproduce
Replay the checks in trace_ids. Minimal repros: create a Glue connection of type NETWORK on a subnet + security group, start a job run on it and call ec2.describe_network_interfaces(Filters=[{'Name':'subnet-id',...}]) while it runs — AWS lists the Glue-managed interface, the emulator lists none; then ec2.delete_security_group on the connection's group — AWS refuses with DependencyViolation. ec2.describe_vpc_endpoint_services(ServiceNames=['com.amazonaws.<region>.glue.sessions']) — the emulator answers InvalidServiceName.
