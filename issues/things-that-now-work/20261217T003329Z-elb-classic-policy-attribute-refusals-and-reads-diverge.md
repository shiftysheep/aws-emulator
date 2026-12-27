Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb.app-cookie-policy-on-a-tcp-listener-rejected elb.connection-draining-disabled-without-a-timeout-keeps-the-stored-timeout elb.describe-deleted-load-balancer-policy-rejected elb.describe-load-balancers-single-item-pages-concatenate-to-the-unpaged-answer elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie elb.proxy-protocol-backend-policy-prefixes-the-client-address-line elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards
Issue-Shape-Id: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Key: elb.app-cookie-policy-on-a-tcp-listener-rejected|run#10|AssertionError|assert got == ("InvalidConfigurationRequest", f"{policy} can be associated only with a "
Issue-Key: elb.connection-draining-disabled-without-a-timeout-keeps-the-stored-timeout|run#14|AssertionError|assert stored == {"Enabled": False, "Timeout": 45}, (
Issue-Key: elb.describe-deleted-load-balancer-policy-rejected|run#11|AssertionError|assert got == expected, f"describing the deleted policy gave {got!r}, expected {expected!r}"
Issue-Key: elb.describe-load-balancers-single-item-pages-concatenate-to-the-unpaged-answer|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {str(result)[:300]!r}")
Issue-Key: elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie|run#31|EndpointRefused|timed_cookies = _first_ok(ctx.endpoint_url(f"http://{dns_name}:8080/"))
Issue-Key: elb.proxy-protocol-backend-policy-prefixes-the-client-address-line|run#18|AssertionError|assert re.fullmatch(rf"{re.escape(name)}-[0-9]+", labels[0]) and labels[1:3] == [
Issue-Key: elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards|_wait_for#13|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# elb: Classic policy/attribute refusals and reads diverge — stickiness-on-TCP and PolicyNotFound messages are emulator-authored, a disabled ConnectionDraining loses its stored Timeout, an over-PageSize DescribeLoadBalancers is accepted, and the published DNSName is an unserved host:port (6 causes)

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetLoadBalancerPoliciesOfListener

## Description
6 net-new causes in the ELB Classic (elasticloadbalancing) emulator. None of the seven failing checks listed below is marked ALREADY FILED or OWNED in this replay report (the elb failures that ARE marked OWNED/ALREADY FILED are skipped and not described here). Cause 5 and Cause 6 are the faults an open issue reports from OTHER recorded keys (20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md, 20261114T111813Z-elb-2-net-new-causes-no-classic-elb.md); those issues carry six other checks' keys, not these, so they are named here rather than relied on.

Cause 1 of 6: the refusal of a session-stickiness policy on a TCP listener is worded by the emulator instead of AWS. Failing check: elb.app-cookie-policy-on-a-tcp-listener-rejected.
AWS: Smithy (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): SetLoadBalancerPoliciesOfListener {LoadBalancerName required, LoadBalancerPort required, PolicyNames required} -> empty output; errors LoadBalancerNotFound (400), ListenerNotFound (400), PolicyNotFound (400) and InvalidConfigurationRequestException -> InvalidConfigurationRequest with httpError 409. An application-cookie stickiness policy applies only to HTTP/HTTPS listeners; AWS refuses the TCP listener with code 'InvalidConfigurationRequest' and the message "<policy-name> can be associated only with a listener with one of HTTP, HTTPS as frontend protocol" — the fixed text is " can be associated only with a listener with one of HTTP, HTTPS as frontend protocol" and the only variable part is the policy name from the request.
Emulator: the code is right but the message is the emulator's own sentence: 'Requested configuration change for LoadBalancer "<lb-name>" is invalid because a session stickiness policy such as <policy-name> can only be enabled for an HTTP or HTTPS listener, and LoadBalancerPort <port> carries the TCP protocol.' (load balancer name, policy name and port are per-run values; the invented sentence frame is the defect).
Why: clients and tooling match on message text as well as code — a log scraper, a user-facing error surface or a test asserting AWS's wording sees a sentence AWS never emits, and the message names the wrong subject (the load balancer and port rather than the policy and the allowed frontend protocols).
Fix: the InvalidConfigurationRequest message built by the SetLoadBalancerPoliciesOfListener handler's protocol check.
Traces: check elb.app-cookie-policy-on-a-tcp-listener-rejected.

Cause 2 of 6: disabling ConnectionDraining without a Timeout discards the stored timeout. Failing check: elb.connection-draining-disabled-without-a-timeout-keeps-the-stored-timeout.
AWS: Smithy: ModifyLoadBalancerAttributes {LoadBalancerName required, LoadBalancerAttributes required} -> {LoadBalancerName, LoadBalancerAttributes}; ConnectionDraining {Enabled required (boolean, default false), Timeout (integer, optional)}. Because Timeout is optional, a request of {ConnectionDraining: {Enabled: false}} changes only Enabled: the RESPONSE reports {Enabled: false, Timeout: 300} (the default projection), while the stored attribute keeps the previously set Timeout — a following DescribeLoadBalancerAttributes reports {Enabled: false, Timeout: 45} after 45 had been set, and a later {ConnectionDraining: {Enabled: true}} with no Timeout picks that 45 up again. The numbers here are whatever the request earlier stored; what is required is that an absent Timeout does not overwrite the stored one.
Emulator: after modify({ConnectionDraining: {Enabled: false}}), DescribeLoadBalancerAttributes reports {'Enabled': False, 'Timeout': 300} — the stored 45 was replaced by the default.
Why: a client that toggles draining off and on silently loses its configured drain timeout and falls back to 300 s, changing how long deregistering or unhealthy instances keep serving; the read-back of a setting the client never sent is wrong state, not just a wrong echo.
Fix: the attribute merge in the ModifyLoadBalancerAttributes handler (and the stored load-balancer attribute state) — an absent optional member must leave the stored value untouched while the response still projects the default.
Traces: check elb.connection-draining-disabled-without-a-timeout-keeps-the-stored-timeout.

Cause 3 of 6: the PolicyNotFound message ends with a period AWS does not emit. Failing check: elb.describe-deleted-load-balancer-policy-rejected.
AWS: Smithy: DescribeLoadBalancerPolicies {LoadBalancerName, PolicyNames} -> {PolicyDescriptions}, errors LoadBalancerNotFound (400) and PolicyNotFoundException -> PolicyNotFound (400, Message: ErrorDescription). Describing a policy that was deleted is refused with code 'PolicyNotFound' and the message "There is no policy with name <policy-name> for load balancer <lb-name>" — fixed text "There is no policy with name " / " for load balancer " with no terminating period; the two names come from the request.
Emulator: the same sentence with a trailing '.' appended: 'There is no policy with name <policy> for load balancer <lb>.'
Why: an exact-match assertion or a message-keyed client branch fails on a one-character difference in an error AWS words precisely; the error message is part of the contract.
Fix: the PolicyNotFound message text in the DescribeLoadBalancerPolicies handler (drop the trailing period).
Traces: check elb.describe-deleted-load-balancer-policy-rejected.

Cause 4 of 6: DescribeLoadBalancers accepts more LoadBalancerNames than the requested PageSize instead of refusing. Failing check: elb.describe-load-balancers-single-item-pages-concatenate-to-the-unpaged-answer.
AWS: Smithy: DescribeLoadBalancers input DescribeAccessPointsInput {LoadBalancerNames, Marker, PageSize (integer, range 1-400)} -> {LoadBalancerDescriptions, NextMarker}; paginated by Marker/NextMarker. Naming more load balancers than PageSize allows is refused with HTTP 400, code 'ValidationError' and the message "The number of input loadbalancers is too big. Maximum allowed size is the specified page length <PageSize>" — the fixed text is "The number of input loadbalancers is too big. Maximum allowed size is the specified page length " and the only variable part is the PageSize value from the request. A PageSize that does cover the named set is answered in one page with no NextMarker.
Emulator: the call answers HTTP 200 with the full LoadBalancerDescriptions list (3 names with PageSize=2); the check fails with "the call was expected to be refused but returned {'LoadBalancerDescriptions': [...]}".
Why: a client that uses PageSize as a bound gets an answer larger than the page it asked for, so paging logic built on that bound (and any test of the documented refusal) is wrong; the request/response contract of the page size is not honoured.
Fix: the input validation of the DescribeLoadBalancers handler — refuse 400 ValidationError when len(LoadBalancerNames) exceeds PageSize, before the listing is built.
Traces: check elb.describe-load-balancers-single-item-pages-concatenate-to-the-unpaged-answer.

Cause 5 of 6: the address a Classic load balancer publishes is a bare <host>:<port> authority of the emulator's own, not the name-derived host it is reached on, so a client given DNSName cannot build a URL from it at all. Failing checks: elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie, elb.proxy-protocol-backend-policy-prefixes-the-client-address-line.
AWS: Smithy: CreateLoadBalancer -> CreateAccessPointOutput {DNSName}, reported identically on DescribeLoadBalancers' LoadBalancerDescription; it is the only address a Classic client is given. Its form is a resolvable HOST name with no embedded port whose first label is '<lb-name>-<id>' and whose next labels are the region and 'elb' ('internal-' prefixed for Scheme='internal'); a client resolves it and connects on the listener's LoadBalancerPort. The <id> digits and the parent suffix are per-environment; required is that the value is a host name encoding the balancer's name and that the emulator answers on it at the endpoint it is reached on.
Emulator: DNSName is '127.0.0.1:<port>'. The proxy-protocol check fails on the form itself — "CreateLoadBalancer returned DNS name '127.0.0.1:37457'" where labels[0] must match '<lb-name>-<digits>' and labels[1:3] must be (<region>, 'elb'). The stickiness check then fails building a URL from it: the harness refuses the endpoint 'http://127.0.0.1:35561:8080/' as "not a http/https/ws/wss/rtmp/rtmps URL with a host" — a port embedded in the published value cannot be combined with the listener port at all, and the announced address is not the endpoint the emulator is reached on.
Why: the single address AWS hands a Classic client is unusable — it is not a host name, so it cannot go in a Host header, a DNS record or a Route 53 alias, and appending the listener port produces an invalid URL. Everything reached through DNSName (listener forwarding, AWSELB stickiness cookies, PROXY-protocol framing) is unreachable.
Fix: the published-address construction in the CreateLoadBalancer handler and the identical projection in DescribeLoadBalancers / the stored load balancer endpoint — publish a resolvable, name- and scheme-derived host with no port, served at the endpoint the emulator is reached on.
Traces: checks elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie, elb.proxy-protocol-backend-policy-prefixes-the-client-address-line. Same fault from other recorded keys: open issues 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md (Cause 2) and 20261114T111813Z-elb-2-net-new-causes-no-classic-elb.md, neither of which owns these two checks.

Cause 6 of 6: the desync-mitigation-mode data-plane scenario reaches no verdict — it is killed at the 60 s replay budget with nothing graded. Failing check: elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards.
AWS: Smithy: ModifyLoadBalancerAttributes carries AdditionalAttributes (list, 0-10) whose key 'elb.http.desyncmitigationmode' takes 'monitor' | 'defensive' | 'strictest'; recorded behavior for the data plane: with the attribute set to 'strictest' a GET that carries a Content-Length header is answered by the load balancer itself with HTTP 400 and never reaches the backend, while under 'monitor' the same request is forwarded and the backend's own 200 body is returned.
Emulator: the check reports only 'Check timed out after 60.0s' — no leg produced a value, so it was still inside a bounded poll (its own budgets are 600 s for provisioning and the InService transition) when the wrapper ended it. Hypothesis: the scenario is blocked by the same two faults as the other Classic data-plane scenarios — a registered instance never reports InService, and the published DNSName is not an address the emulator serves (Cause 5) — so the desync legs are never entered; whether the attribute is honoured on the wire is not observable from this check.
Why: a client cannot verify that the strictest desync mode refuses an ambiguous request, so a security-relevant HTTP-desync protection is unobservable and any gate built on it silently passes.
Fix: the Classic data plane — instance health settling (a registered backend must reach InService) and the published listener address (Cause 5) — and then the desync-mitigation-mode evaluation on the listener's request path.
Traces: check elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards.

## Evidence
Per-service pass rate this replay: elb 13/28 (46%), 15 failed; the OWNED checks (cross-zone, instance-health, both lb-cookie-stickiness, out-of-service, registered-instance-serves-real-http) and the ALREADY FILED one (backend-server-policy-naming-an-absent-policy-rejected, blocked by the unimplemented SetLoadBalancerPoliciesForBackendServer stub) are skipped. The remaining failures, quoted from the report:

  #### [mismatch] elb.app-cookie-policy-on-a-tcp-listener-rejected
  AssertionError: enabling the app cookie policy on the TCP listener answered ('InvalidConfigurationRequest', 'Requested configuration change for LoadBalancer "sim2real-clb-8d5bc596a2e0" is invalid because a session stickiness policy such as sim2real-app-1bf04485e1e9 can only be enabled for an HTTP or HTTPS listener, and LoadBalancerPort 8443 carries the TCP protocol.')
  Expected: ('InvalidConfigurationRequest', '<policy> can be associated only with a listener with one of HTTP, HTTPS as frontend protocol')

  #### [mismatch] elb.connection-draining-disabled-without-a-timeout-keeps-the-stored-timeout
  AssertionError: after disabling without a Timeout the load balancer reports {'Enabled': False, 'Timeout': 300}
  Expected: DescribeLoadBalancerAttributes reports {'Enabled': False, 'Timeout': 45} (the stored timeout survives), while the ModifyLoadBalancerAttributes response projects {'Enabled': False, 'Timeout': 300}; re-enabling with no Timeout then answers {'Enabled': True, 'Timeout': 45}.

  #### [mismatch] elb.describe-deleted-load-balancer-policy-rejected
  AssertionError: describing the deleted policy gave ('PolicyNotFound', 'There is no policy with name sim2real-gone-7728b98b43e0 for load balancer sim2real-pol-3354692a108d.'), expected ('PolicyNotFound', 'There is no policy with name sim2real-gone-7728b98b43e0 for load balancer sim2real-pol-3354692a108d')  [the difference is the trailing period]

  #### [mismatch] elb.describe-load-balancers-single-item-pages-concatenate-to-the-unpaged-answer
  AssertionError: the call was expected to be refused but returned "{'LoadBalancerDescriptions': [{'LoadBalancerName': 'sim2real-pg-af8b724a7a98', 'DNSName': '127.0.0.1:33795', ..."
  Expected for DescribeLoadBalancers(LoadBalancerNames=[3 names], PageSize=2): ('ValidationError', 'The number of input loadbalancers is too big. Maximum allowed size is the specified page length 2')

  #### [error] elb.lb-cookie-policy-without-expiration-issues-a-browser-session-cookie
  simparity.target.EndpointRefused: endpoint 'http://127.0.0.1:35561:8080/' is not a http/https/ws/wss/rtmp/rtmps URL with a host

  #### [mismatch] elb.proxy-protocol-backend-policy-prefixes-the-client-address-line
  AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:37457'   [labels[0] must match '<lb-name>-<digits>' and labels[1:3] must be (<region>, 'elb')]

  #### [mismatch] elb.strictest-desync-mode-answers-400-to-a-get-with-content-length-that-monitor-forwards
  Error: Check timed out after 60.0s   [no assertion value produced; the check's own budgets are 600 s]

Model evidence (com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7): SetLoadBalancerPoliciesOfListener errors LoadBalancerNotFound 400 / ListenerNotFound 400 / PolicyNotFound 400 / InvalidConfigurationRequest 409; ConnectionDraining {Enabled required default false, Timeout optional}; DescribeLoadBalancerPolicies error PolicyNotFound 400 (Message: ErrorDescription); DescribeLoadBalancers input {LoadBalancerNames, Marker, PageSize range 1-400} output {LoadBalancerDescriptions, NextMarker}; CreateLoadBalancer output {DNSName}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), elb checks.
2. Cause 1: create an internal Classic load balancer with an HTTP:80 and a TCP:8443 listener, CreateAppCookieStickinessPolicy(PolicyName=<p>, CookieName=ordersession), then SetLoadBalancerPoliciesOfListener(LoadBalancerPort=8443, PolicyNames=[<p>]). Expected: 409 InvalidConfigurationRequest "<p> can be associated only with a listener with one of HTTP, HTTPS as frontend protocol"; observe the emulator's own sentence instead. (The same policy on port 80 must still be accepted.)
3. Cause 2: ModifyLoadBalancerAttributes({ConnectionDraining: {Enabled: true, Timeout: 45}}), then ModifyLoadBalancerAttributes({ConnectionDraining: {Enabled: false}}) with no Timeout, then DescribeLoadBalancerAttributes. Expected stored {Enabled: false, Timeout: 45} (response projects Timeout 300); observe stored Timeout 300. Re-enabling with no Timeout must answer Timeout 45.
4. Cause 3: CreateLoadBalancerPolicy then DeleteLoadBalancerPolicy, then DescribeLoadBalancerPolicies(LoadBalancerName=<lb>, PolicyNames=[<deleted>]). Expected PolicyNotFound "There is no policy with name <p> for load balancer <lb>" with no trailing period; observe the period.
5. Cause 4: create 3 load balancers, then DescribeLoadBalancers(LoadBalancerNames=[all 3], PageSize=2). Expected 400 ValidationError "The number of input loadbalancers is too big. Maximum allowed size is the specified page length 2"; observe a 200 carrying all three descriptions. (PageSize=3 over the same names must answer one page with no NextMarker.)
6. Cause 5: CreateLoadBalancer and read DNSName (and read it from DescribeLoadBalancers). Expected a resolvable host '<lb-name>-<id>.<region>.elb....' with no port, served at the endpoint under test; observe '127.0.0.1:<port>', which also makes 'http://<DNSName>:<listener port>/' an invalid URL.
7. Cause 6: set the load balancer attribute elb.http.desyncmitigationmode to 'strictest', register a backend, wait for InService, and send a GET carrying a Content-Length header through the published address; then repeat under 'monitor'. Expected: 400 from the load balancer under 'strictest' and the backend's 200 body under 'monitor'; observe the scenario never reaching any of those legs.
