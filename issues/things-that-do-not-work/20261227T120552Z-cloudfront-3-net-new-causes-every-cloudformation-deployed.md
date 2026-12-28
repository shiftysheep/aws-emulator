Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.deploy-cache-policy-cfn-enforced-on-distribution cloudfront.deploy-cache-policy-cfn-ttl-enforced cloudfront.deploy-cache-policy-enforced-via-cloudformation cloudfront.deploy-cloudfront-distribution-serves-origin-content cloudfront.deploy-distribution-cfn-serves-live-content cloudfront.deploy-distribution-cfn-serves-live-traffic cloudfront.deploy-distribution-serves-content-via-cloudformation cloudfront.distribution-forwarded-values-with-cache-policy-rejected cloudfront.distribution-tenant-allow-takeover-moves-active-domain cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.deploy-cache-policy-cfn-enforced-on-distribution|_deploy_cfn_stack#1|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 1200})
Issue-Key: cloudfront.deploy-cache-policy-cfn-ttl-enforced|_wait_stack_status#12|AssertionError|raise AssertionError(
Issue-Key: cloudfront.deploy-cache-policy-enforced-via-cloudformation|run#10|WaiterError|cfn.get_waiter("stack_create_complete").wait(
Issue-Key: cloudfront.deploy-cloudfront-distribution-serves-origin-content|_deploy_cfn#4|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 900})
Issue-Key: cloudfront.deploy-distribution-cfn-serves-live-content|_wait_stack_status#13|AssertionError|raise AssertionError(f"stack {stack_name} entered {status} while waiting for {target_status}")
Issue-Key: cloudfront.deploy-distribution-cfn-serves-live-traffic|_deploy_cfn_stack#1|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 1200})
Issue-Key: cloudfront.deploy-distribution-serves-content-via-cloudformation|run#9|WaiterError|cfn.get_waiter("stack_create_complete").wait(
Issue-Key: cloudfront.distribution-forwarded-values-with-cache-policy-rejected|run#7|AssertionError|assert message == _MIN_TTL_WITH_CACHE_POLICY, f"expected message {_MIN_TTL_WITH_CACHE_POLICY!r}, got {message!r}"
Issue-Key: cloudfront.distribution-tenant-allow-takeover-moves-active-domain|run#20|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused|run#21|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudfront: 3 net-new causes — every CloudFormation-deployed distribution rolls back on its AWS::S3::Bucket, the CachePolicyId+legacy-field refusal names ForwardedValues where AWS names MinTTL, and ConnectionGroup.RoutingEndpoint is published as an ip:port authority again

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack, CreateDistribution, CreateConnectionGroup

## Description
THIS BUNDLE CONTAINS 3 CAUSES. A fixer must close all three before submitting.

--- Cause 1 of 3: every CloudFormation-deployed CloudFront distribution rolls back because the AWS::S3::Bucket beside it ends CREATE_FAILED with S3's AuthorizationHeaderMalformed. ---
Failing check ids: cloudfront.deploy-cache-policy-cfn-enforced-on-distribution, cloudfront.deploy-cache-policy-cfn-ttl-enforced, cloudfront.deploy-cache-policy-enforced-via-cloudformation, cloudfront.deploy-cloudfront-distribution-serves-origin-content, cloudfront.deploy-distribution-cfn-serves-live-content, cloudfront.deploy-distribution-cfn-serves-live-traffic, cloudfront.deploy-distribution-serves-content-via-cloudformation.
AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own Region (CreateBucketConfiguration.LocationConstraint = that Region outside us-east-1); that resource reaches ResourceStatus CREATE_COMPLETE and the stack reaches StackStatus CREATE_COMPLETE, at which point the distribution's cache policy and TTLs are observable at the edge. Smithy (com.amazonaws.s3#CreateBucket) models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose Region does not match the addressed endpoint and is never a correct answer to a CreateBucket addressed to and signed for the caller's own Region. Recorded behavior: these checks' own direct s3 calls, signed for the request Region, ARE accepted by this emulator.
Emulator: the bucket resource ends CREATE_FAILED with ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest), and the stack settles ROLLBACK_COMPLETE — the AWS::CloudFront::OriginAccessControl and AWS::CloudFront::CachePolicy in the same stack reach CREATE_COMPLETE cleanly. The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two Region names are values (the Region signed for and the Region the emulator expects), and ids, token, attempt count and generated names are per-run. Hypothesis (stated by neither the model nor the recording): CloudFormation's in-process S3 client signs for the stack's Region while the S3 front-end's credential-scope gate fixes the expected Region at us-east-1 for internally originated calls.
Why: the documented way to stand a distribution up — one template holding the origin bucket, the OAC and the distribution — cannot be deployed outside us-east-1, so no CFN-deployed distribution ever serves origin content and no cache-policy TTL is ever enforced at the edge.
Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the Region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a regional bucket. Open issues report this gate behind other front doors without carrying these replay keys, e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md.
Traces: the seven check ids above.

--- Cause 2 of 3: a cache behavior carrying CachePolicyId together with the legacy ForwardedValues+TTL triple is refused naming the wrong parameter. ---
Failing check ids: cloudfront.distribution-forwarded-values-with-cache-policy-rejected.
AWS: Smithy (com.amazonaws.cloudfront#DefaultCacheBehavior) marks ForwardedValues, MinTTL, DefaultTTL and MaxTTL @deprecated and documents "A DefaultCacheBehavior must include either a CachePolicyId or ForwardedValues" — the two generations are mutually exclusive. Recorded behavior: CreateDistribution with a DefaultCacheBehavior that sets CachePolicyId AND ForwardedValues AND MinTTL/DefaultTTL/MaxTTL is refused HTTP 400 InvalidArgument with the message "The parameter MinTTL cannot be used when a cache policy is associated to the cache behavior." — AWS validates the TTL members before the ForwardedValues member, so MinTTL is the parameter named. The message is entirely fixed text apart from the parameter name, which is the FIRST legacy member AWS rejects for that behavior.
Emulator: the same request is refused 400 InvalidArgument — the status and code are right — but the message is "The parameter ForwardedValues cannot be used when a cache policy is associated to the cache behavior." The emulator checks ForwardedValues first, so it names a different parameter than AWS does for the same submitted behavior. (The rest of this check passes: no distribution is leaked, the modern-only config is accepted without back-filled ForwardedValues, and the legacy-only config round-trips verbatim without being migrated onto a managed cache policy.)
Why: a client that reads the message to learn which field to remove is told to drop ForwardedValues, removes it, and is then refused again on MinTTL — one remediation round trip per legacy member instead of the one AWS reports. Tooling that matches AWS's sentence sees a sentence AWS never emits for this request.
Fix: the cache-behavior conflict validation in the cloudfront CreateDistribution/UpdateDistribution handler — when CachePolicyId is present, the legacy members must be checked in AWS's order so MinTTL is reported first, and the message must interpolate the parameter actually reported.
Traces: cloudfront.distribution-forwarded-values-with-cache-policy-rejected.

--- Cause 3 of 3: ConnectionGroup.RoutingEndpoint is published as an "<ip>:<port>" authority instead of a DNS name (regression). ---
Failing check ids: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused.
This regresses fixed issue 20261225T093127Z-cloudfront-5-net-new-causes-a-null-member.md (its Cause 2 carried these same two replay keys and the same assertion); the two checks are failing on that field again, now at '127.0.0.1:40095' and '127.0.0.1:35305'.
AWS: Smithy (com.amazonaws.cloudfront#ConnectionGroup), member RoutingEndpoint: "The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net." The value is therefore a DNS host name — two or more dot-separated labels — never an IP literal and never an authority carrying a port.
Emulator: CreateConnectionGroup answers 200 with RoutingEndpoint set to the emulator's own bind address and port, of the form "<ip>:<port>". Both tenant-domain-takeover checks stop on the first read of that field. The specific address and port are per-run values and are not the requirement; the requirement is the DNS-name FORM.
Why: RoutingEndpoint is exactly the value a client installs as the target of a Route 53 alias or CNAME for a tenant domain. An authority with a port (or a bare IP) is not a legal DNS target, so no tenant domain can be pointed at the connection group and the whole multi-tenant domain lifecycle — claim, takeover with AllowTakeover, and the refusal of a takeover — stays unreachable.
Fix: the connection-group state/serializer in the cloudfront handlers that produce ConnectionGroup (CreateConnectionGroup, GetConnectionGroup, ListConnectionGroups, and the default group synthesized by CreateDistributionTenant) — RoutingEndpoint must be synthesized as the group's DNS name; where the emulator is actually reached belongs in endpoint resolution, not in this field.
Traces: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: service heading `cloudfront` scored 508/540 (94%), 32 failed; the ten failures bundled here are the ones not already owned by an open issue.

Cause 1 — the seven CFN deploy checks:
  Expected (AWS): StackStatus 'CREATE_COMPLETE'.
  Actual (emulator): botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE" at least once (deploy-cache-policy-cfn-enforced-on-distribution, deploy-cache-policy-enforced-via-cloudformation, deploy-cloudfront-distribution-serves-origin-content, deploy-distribution-cfn-serves-live-traffic, deploy-distribution-serves-content-via-cloudformation); AssertionError: stack <name> entered ROLLBACK_COMPLETE while waiting for CREATE_COMPLETE (deploy-distribution-cfn-serves-live-content).
  deploy-cache-policy-cfn-ttl-enforced quotes the whole event trail: ['<stack>[ROLLBACK_COMPLETE]: ', 'Policy[DELETE_COMPLETE]: ', 'OAC[DELETE_COMPLETE]: ', 'Bucket[DELETE_COMPLETE]: ', '<stack>[ROLLBACK_IN_PROGRESS]: The following resource(s) failed to create: [Bucket]. Rollback requested by user.', 'OAC[CREATE_COMPLETE]: ', 'Policy[CREATE_COMPLETE]: ', 'Bucket[CREATE_FAILED]: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)', ...]. Only the bucket failed; the CachePolicy and OAC reached CREATE_COMPLETE.

Cause 2 — cloudfront.distribution-forwarded-values-with-cache-policy-rejected:
  Expected (AWS): (400, 'InvalidArgument', 'The parameter MinTTL cannot be used when a cache policy is associated to the cache behavior.')
  Actual (emulator): (400, 'InvalidArgument', 'The parameter ForwardedValues cannot be used when a cache policy is associated to the cache behavior.')
  for CreateDistribution whose DefaultCacheBehavior sets CachePolicyId=<managed CachingOptimized>, ForwardedValues={QueryString:false, Cookies:{Forward:none}, Headers:{Quantity:0}, QueryStringCacheKeys:{Quantity:0}}, MinTTL=0, DefaultTTL=86400, MaxTTL=31536000. Both sentences are fixed text apart from the parameter name.

Cause 3 — cloudfront.distribution-tenant-allow-takeover-moves-active-domain and cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused:
  AssertionError: unexpected RoutingEndpoint form: '127.0.0.1:40095' (and '127.0.0.1:35305' in the second check).
  The checks accept any value matching ^[a-z0-9]+(\.[a-z0-9-]+)+$ — a DNS name such as d111111abcdef8.cloudfront.net, per the ConnectionGroup.RoutingEndpoint model documentation. The addresses and ports quoted are per-run values.

## Steps to Reproduce
Build and boot the emulator from this checkout in a non-us-east-1 Region, then:

Cause 1: CreateStack with an AWS::S3::Bucket (explicit BucketName), an AWS::CloudFront::OriginAccessControl, an AWS::CloudFront::CachePolicy and an AWS::CloudFront::Distribution whose origin Fn::GetAtts the bucket. Poll DescribeStacks until terminal: it must reach CREATE_COMPLETE, not ROLLBACK_COMPLETE with the bucket row CREATE_FAILED carrying S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'".

Cause 2: CreateDistribution with a single custom origin and a DefaultCacheBehavior that sets CachePolicyId to a managed cache policy AND ForwardedValues AND MinTTL/DefaultTTL/MaxTTL. Read the 400 body's Code and Message: the code must be InvalidArgument and the message "The parameter MinTTL cannot be used when a cache policy is associated to the cache behavior." Then confirm the controls still hold: CachePolicyId-only is accepted with no back-filled ForwardedValues, and ForwardedValues+TTL-only is accepted and round-trips verbatim with no CachePolicyId added.

Cause 3: CreateConnectionGroup(Name=<name>, Ipv6Enabled=false, Enabled=true) and read ConnectionGroup.RoutingEndpoint (also via GetConnectionGroup and the default group synthesized by CreateDistributionTenant). It must be a DNS host name of two or more dot-separated labels, not an "<ip>:<port>" authority.

Or replay the check ids listed in trace_ids.
