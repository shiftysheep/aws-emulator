Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query|_claim#5|AssertionError|assert all(ipaddress.ip_address(a).is_global for a in addresses), (
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 4de41c18eaa6f999092dbbc1a07aeca0adae3068

# route53resolver: the in-VPC VPC Resolver answers a recursive query for a public name with the loopback address 127.0.0.1 instead of globally routable addresses, so the non-recursive REFUSED half is still never reached

> _Note: this issue was identified against the code base at commit `4de41c18eaa6f999092dbbc1a07aeca0adae3068`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveDnsQuery

## Description
Cause 1 of 1: a recursive A query (RD set) sent from inside the VPC to the VPC Resolver (the VPC CIDR's base address + 2, TCP 53) for a public name is answered RCODE NOERROR, but the answer section resolves the name to the loopback address 127.0.0.1 rather than to globally routable (public) addresses. Failing check id: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query.

AWS: recorded behavior only — the DNS data plane is not in the Smithy model (smithy_query on com.amazonaws.route53resolver#Route53Resolver models only the control plane; there is no DNS wire operation to cite). Per https://docs.aws.amazon.com/vpc/latest/userguide/AmazonDNS-concepts.html and https://docs.aws.amazon.com/Route53/latest/DeveloperGuide/resolver.html the VPC Resolver performs recursion on behalf of VPC clients: an A query with RD set for a name that exists in public DNS (here the host of the caller's own Lambda function URL, a <url-id>.lambda-url.<region>.on.aws name) is answered with RCODE NOERROR, RA and RD set, AA clear, the question section echoed verbatim, and an answer section (after any CNAME chain) of A records that are globally routable unicast addresses — never loopback, link-local or other non-global space. The same question with RD clear is answered RCODE REFUSED with an empty answer section and zero authority records.

Emulator: the recursive query now reaches NOERROR with the question echoed correctly (the SERVFAIL/question-echo defect of the previously fixed 20261216T223040Z-route53resolver-the-in-vpc-vpc-resolver-still-answers.md no longer reproduces), but the A record the VPC Resolver hands back for that public name is 127.0.0.1 — a loopback address, which is not globally routable. The check asserts the address class, not any particular address, and fails with: AssertionError: the public name resolved to non-public addresses ['127.0.0.1']. Because that assertion is the first claim after the recursive control, the second and third claims of the check — the RD-clear query being answered REFUSED with no answer and no authority, and a following recursive query still answering NOERROR with public addresses — are never exercised at all.

Why: a workload inside a VPC resolves names only through the VPC Resolver. A client that resolves a public AWS name and then connects to the result is handed its own loopback interface: the connection either fails or, worse, silently reaches a service listening locally instead of the named one. Any client that checks the address class it was given (SDKs, proxies and SSRF/egress guards routinely reject loopback and link-local answers for public names) treats the answer as invalid and fails closed. The whole non-recursive-refusal contract, which is the other half of the Resolver's documented behavior, is also left unverified behind this failure.

Fix: the VPC Resolver data plane's recursive resolution path for names outside the VPC's private hosted zones — the record it synthesizes must be an address in globally routable space for a name that resolves publicly, not the emulator's own loopback. Note the related open issue 20261221T203115Z-iam-lambda-logs-sts-reopens-createfunctionurlconfig-again-publishes.md: CreateFunctionUrlConfig publishes a <url-id>.lambda-url.<region>.localhost:<port> FunctionUrl, so the name the resolver is asked for may itself be the emulator's .localhost form; that issue is a lambda-service issue and does not cover what the Resolver answers for the name it is given, which is the divergence here.

Traces: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query.

## Evidence
route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query:
  setup: a Lambda function in the VPC whose security group permits egress only to TCP 53 of the VPC Resolver (<VPC CIDR network address> + 2); the handler forwards a raw DNS message over TCP and returns the raw reply, so the query cannot leave the VPC and the reply is the emulator's own VPC Resolver.
  request: an A query with RD set for the host of the function's own CreateFunctionUrlConfig URL (a name that resolves in public DNS on AWS).
  expected: rcode NOERROR, ra=True, rd=True, aa=False, question echoed as [(<function-url host>, QTYPE 1)], and every A address in the answer globally routable (ipaddress.ip_address(a).is_global is True).
  actual: rcode NOERROR with the question echoed correctly, but the answer resolves the name to ['127.0.0.1'] — AssertionError: the public name resolved to non-public addresses ['127.0.0.1'] (check file line 308, raised from run() line 336).
  not reached because of the above: the RD-clear query expected to answer (rcode, answers, authority) == ('REFUSED', [], 0), and the follow-up recursive query expected to answer NOERROR with public addresses again.

The divergence is in the address class of the answer, not in a specific address value: any globally routable address satisfies the recorded AWS behavior, and loopback (127.0.0.0/8), link-local and other non-global space does not.

## Steps to Reproduce
1. ec2:CreateSecurityGroup in the VPC, revoke its default egress, and authorize egress only to TCP 53 of <VPC CIDR network address + 2>.
2. lambda:CreateFunction in that VPC/security group with a handler that sends a raw DNS message to a given server over TCP 53 and returns the raw reply; wait for State == Active.
3. lambda:CreateFunctionUrlConfig(FunctionName=<name>, AuthType='AWS_IAM') and take the URL's host name.
4. Invoke the function with an A query for that host with RD set, addressed to the VPC Resolver. The reply is NOERROR but the A record is 127.0.0.1; AWS answers with globally routable addresses for a name that resolves in public DNS.
5. Send the same question with RD clear: AWS answers REFUSED with no answer and no authority records (not reached today because step 4 fails first).
6. Send a recursive query again: AWS answers NOERROR with public addresses, showing the refusal is about the RD bit alone (not reached today).
7. Replay: run_behavioral_suite and re-run route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query.
