Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.default-listener-rules-describe-tags-return-empty-lists elbv2.load-balancer-name-with-internal-prefix-rejected elbv2.tcp-listener-alpn-policy-rejected elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected elbv2.deregistered-lambda-target-listener-answers-503-rejected-until-registered elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names elbv2.deep-elbv2-2-nlbwire-preserve-client-ip-disabled-sources-from-nlb-eni elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2|DescribeTags|RuleNotFound
Issue-Key: elbv2.load-balancer-name-with-internal-prefix-rejected|run#10|AssertionError|assert masked == _PREFIX_REFUSAL, f"a name beginning with internal- was refused with {got!r}"
Issue-Key: elbv2.tcp-listener-alpn-policy-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {out!r}")
Issue-Key: elbv2.deregistered-lambda-target-listener-answers-503-rejected-until-registered|run#26|AssertionError|assert body == _UNAVAILABLE, f"the 503 body is not the load balancer's own page: {body!r}"
Issue-Key: elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names|_bare_host#9|AssertionError|assert not re.search(r"[:/@?#\s]", host), f"{label} DNSName is not a bare host: {host!r}"
Issue-Key: elbv2.deep-elbv2-2-nlbwire-preserve-client-ip-disabled-sources-from-nlb-eni|_poll_until#26|Timeout|time.sleep(interval_s)
Issue-Key: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection|_wait_stack#39|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# elbv2: 8 net-new causes — DNSName published as host:port, missing CreateListener/RegisterTargets validation, DescribeTags refuses default rules, 503 page body empty

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Eight independent root causes in the elasticloadbalancingv2 emulator, each grounded in its own failing behavioral check.

Cause 1 of 8: DescribeTags refuses a listener's default rule.
  AWS:      Smithy: DescribeTags.ResourceArns (required) accepts listener-rule ARNs; modeled errors include RuleNotFoundException (awsQueryError RuleNotFound, HTTP 400). A listener's implicitly created default rule IS a taggable rule resource: DescribeTags on it answers HTTP 200 with one TagDescription whose ResourceArn is that rule ARN and whose Tags list is empty.
  Emulator: DescribeTags on the default rule ARN answers HTTP 400 RuleNotFound with message 'One or more rules not found' — the default rule is not in the tag/rule registry at all.
  Why:      Any client that enumerates a listener's rules (DescribeRules) and then asks for their tags — console, tag-based inventory, Terraform refresh — gets a hard 400 instead of an empty tag list, and the whole enumeration fails.
  Fix:      the DescribeTags handler / the listener-rule state: mint the default rule as a first-class rule resource at CreateListener time so it resolves for tag lookups.
  Traces:   elbv2.default-listener-rules-describe-tags-return-empty-lists

Cause 2 of 8: the 'internal-' name refusal message uses the wrong fixed text.
  AWS:      Smithy: CreateLoadBalancer.Name is required (LoadBalancerName). AWS refuses a name beginning with 'internal-' with error code ValidationError and the message "The load balancer name '<name>' cannot begin with 'internal-'". Fixed text: "The load balancer name '" ... "' cannot begin with 'internal-'"; the only variable part is the requested Name, taken from the request.
  Emulator: refuses with the right code ValidationError but the message "Load balancer name '<name>' cannot begin with 'internal-'" — the leading fixed text is 'Load balancer name' instead of 'The load balancer name'.
  Why:      clients and tests that match the documented refusal text (and users reading it) see a message AWS never emits; message text is a requirement, not cosmetic.
  Fix:      the CreateLoadBalancer handler's name validation message template.
  Traces:   elbv2.load-balancer-name-with-internal-prefix-rejected

Cause 3 of 8: CreateListener accepts AlpnPolicy on a non-secure (TCP) listener.
  AWS:      Smithy: CreateListener.AlpnPolicy (AlpnPolicyName list) with modeled ALPNPolicyNotSupportedException; the recording shows AWS refusing a TCP listener carrying AlpnPolicy with code ValidationError and message 'ALPN policy cannot be set for non secure listeners' (fixed text, no variable part), and creating no listener.
  Emulator: returns HTTP 200 and creates the listener, echoing Protocol 'TCP', Port 80 and AlpnPolicy ['HTTP2Preferred'].
  Why:      an invalid NLB listener is created; the client believes ALPN negotiation is configured on a TCP passthrough listener, which can never behave that way.
  Fix:      CreateListener validation — reject AlpnPolicy unless Protocol is TLS.
  Traces:   elbv2.tcp-listener-alpn-policy-rejected

Cause 4 of 8: RegisterTargets accepts an ALB target in a group whose port no listener serves.
  AWS:      Smithy: RegisterTargets models InvalidTargetException; the recording shows AWS refusing with code ValidationError and message 'If the target type is ALB, the target must have at least one listener that matches the target group port' (fixed text; no variable part), leaving the group's target list empty.
  Emulator: returns HTTP 200 with an empty body and registers the ALB in the port-8080 group even though the ALB has no listener on 8080.
  Why:      a target group that can never route is reported as registered; a caller that depends on the refusal to catch a port mismatch ships a broken ALB-as-target chain.
  Fix:      RegisterTargets validation for TargetType 'alb' — cross-check the group's Port against the target ALB's listener ports.
  Traces:   elbv2.register-alb-target-without-a-listener-on-the-group-port-rejected

Cause 5 of 8: the load balancer's own 503 page body is empty.
  AWS:      recorded behavior only. With no registered target an ALB answers HTTP 503 with its own nginx-style page body: '<html>\r\n<head><title>503 Service Temporarily Unavailable</title></head>\r\n<body>\r\n<center><h1>503 Service Temporarily Unavailable</h1></center>\r\n</body>\r\n</html>\r\n'. The whole body is fixed text; nothing in it comes from the request.
  Emulator: answers status 503 with an empty body ('').
  Why:      a client (or a browser, or a synthetic canary) that distinguishes the balancer's own refusal page from a target-produced 503 cannot tell them apart; the body is part of the documented data-plane answer.
  Fix:      the ALB data-plane serializer for the no-healthy-target refusal.
  Traces:   elbv2.deregistered-lambda-target-listener-answers-503-rejected-until-registered

Cause 6 of 8: CreateLoadBalancer publishes DNSName as 'host:port' rather than a bare regional hostname.
  AWS:      Smithy: CreateLoadBalancer output LoadBalancers[].DNSName. AWS publishes a bare DNS host name with no port — for an internal balancer 'internal-<name>-<id>.<region>.elb.amazonaws.com', for an internet-facing one '<name>-<id>.<region>.elb.amazonaws.com'. The name, id and region come from the request/state; the shape (bare host, 'internal-' prefix for internal scheme, no colon, no port) is the requirement.
  Emulator: DNSName reads a loopback endpoint with a port, e.g. '127.0.0.1:34131' — not a host name at all.
  Why:      every consumer that treats DNSName as a hostname (Route 53 alias targets, CloudFront origins, DNS resolution, clients that append their own port) breaks. Open issue 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md covers other checks of the same family but does NOT carry this check's replay key, so it is filed here.
  Fix:      the CreateLoadBalancer/DescribeLoadBalancers serializer and the load-balancer state that mints DNSName; the listening address must stay separate from the published name.
  Traces:   elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names

Cause 7 of 8: an NLB with preserve_client_ip disabled never completes a wire exchange.
  AWS:      recorded behavior only. With target_group 'preserve_client_ip.enabled' = false an NLB forwards to the instance target sourced from the NLB's own ENI address in the target's subnet, and the target observes that connection.
  Emulator: the check exhausts its whole 60 s budget and is killed — the emulator never produces the backend exchange the check waits on.
  Why:      source-IP behaviour of an NLB is unobservable, so a client cannot verify or rely on preserve-client-IP semantics at all.
  Fix:      the NLB data-plane forwarding path and the preserve_client_ip target-group attribute it honours.
  Traces:   elbv2.deep-elbv2-2-nlbwire-preserve-client-ip-disabled-sources-from-nlb-eni

Cause 8 of 8: a rule update that replaces a target group under deletion protection never settles.
  AWS:      recorded behavior only. The recorded run completes the rule update / target-group replacement with deletion protection within budget.
  Emulator: the check exhausts its 60 s budget and is killed; the emulator never reaches the settled state the check polls for.
  Why:      a caller performing the ordinary update sequence hangs instead of converging, so the operation is effectively unavailable.
  Fix:      the ModifyRule / DeleteTargetGroup deletion-protection path and the state transitions it drives.
  Traces:   elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection

## Evidence
Cause 1: DescribeTags(default rule ARN) -> botocore.errorfactory.RuleNotFoundException: An error occurred (RuleNotFound) when calling the DescribeTags operation: One or more rules not found. Expected HTTP 200 with one TagDescription carrying an empty Tags list.
Cause 2: got ('ValidationError', "Load balancer name 'internal-sim2real-35fa872e30e8' cannot begin with 'internal-'"); expected ('ValidationError', "The load balancer name '<name>' cannot begin with 'internal-'").
Cause 3: CreateListener(Protocol='TCP', Port=80, AlpnPolicy=['HTTP2Preferred']) -> HTTP 200, listener created with 'AlpnPolicy': ['HTTP2Preferred']; expected ('ValidationError', 'ALPN policy cannot be set for non secure listeners') and no listener.
Cause 4: RegisterTargets(group on port 8080, Targets=[{Id: <alb-arn>}]) -> HTTP 200 (content-length 260); expected ('ValidationError', 'If the target type is ALB, the target must have at least one listener that matches the target group port') and no registration.
Cause 5: GET through the listener with the lambda target deregistered -> 503 with body ''; expected the balancer's own 503 Service Temporarily Unavailable HTML page.
Cause 6: DescribeLoadBalancers -> DNSName '127.0.0.1:34131'; expected a bare host such as 'internal-<name>-<id>.<region>.elb.amazonaws.com' (assertion: "ALB DNSName is not a bare host").
Cause 7: 'Check timed out after 60.0s' — no backend exchange observed.
Cause 8: 'Check timed out after 60.0s' — update never settled.

## Steps to Reproduce
Replay the behavioral suite and run the elbv2 checks listed in trace_ids. Minimal repros: (1) CreateListener on an ALB, DescribeRules to get the default rule ARN, DescribeTags on it; (2) CreateLoadBalancer(Name='internal-xyz'); (3) CreateListener on an NLB with Protocol=TCP, Port=80 and AlpnPolicy=['HTTP2Preferred']; (4) create an ALB with a listener only on port 80, create an 'alb'-type target group on port 8080, RegisterTargets the ALB into it; (5) create an ALB with a lambda target group, deregister the target, GET through the listener and read the 503 body; (6) CreateLoadBalancer and read DNSName.
