Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.distribution-tenant-allow-takeover-moves-active-domain cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.distribution-tenant-allow-takeover-moves-active-domain|run#20|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused|run#21|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1|run#10|AssertionError|assert legacy["FunctionErrorMessage"] == (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: d566fb982a39c97a4f2e4e1cf1b90562515226c6

# cloudfront: 2 net-new causes — a distribution tenant's connection group publishes RoutingEndpoint as a host:port authority instead of a DNS name, and TestFunction's runtime-1.0 ReferenceError message omits AWS's quoted identifier and "in <line>" suffix

> _Note: this issue was identified against the code base at commit `d566fb982a39c97a4f2e4e1cf1b90562515226c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnectionGroup

## Description
Two net-new root causes in the cloudfront emulator, found by replaying the behavioral suite. Both are fidelity defects in what the emulator publishes to a client; neither is marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 2: the connection group serving a distribution tenant publishes RoutingEndpoint as a bare <ip>:<port> authority, not a DNS name.
AWS: Smithy — ConnectionGroup.RoutingEndpoint is documented as "The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net." The value is therefore always a DNS hostname: a sequence of dot-separated DNS labels with no port component and no scheme, which a client resolves and then CNAMEs its alternate domain name at. The same shape is returned by CreateConnectionGroup, GetConnectionGroup, GetConnectionGroupByRoutingEndpoint and ListConnectionGroups, and is what CreateDistributionTenant's tenant is reached through.
Emulator: RoutingEndpoint comes back as the emulator's listener authority, e.g. '127.0.0.1:33311' and '127.0.0.1:33719' in two independent replays. That is not a hostname at all: it contains a colon-port and its leading label is numeric, so it fails even a generic DNS-host form check (^[a-z0-9]+(\.[a-z0-9-]+)+$). (The loopback address and port number themselves vary per run and are not the requirement — the requirement is that the field hold a DNS name in CloudFront's host form.)
Why: a client cannot use the value for its documented purpose. It cannot be put on the right-hand side of a Route 53 ALIAS/CNAME record for the tenant's alternate domain name, it cannot be passed back to GetConnectionGroupByRoutingEndpoint as a routing endpoint, and any client that splits the field on '.' to recover the distribution d-label gets garbage. Every tenant/alternate-domain workflow built on connection groups breaks before it reaches the behavior it is testing. Note the related open issue 20261227T000303Z-acm-cloudfront-s3-a-tenant-only-distribution-s.md, which reports a RoutingEndpoint that at least HAS the <d-label>.cloudfront.net form but is unserved; that issue does not cover this one, where the field is not a DNS name in the first place.
Fix: the connection-group creation/readback path — whatever assigns RoutingEndpoint when a default or explicit connection group is created (and the serializer that renders ConnectionGroup) must mint a CloudFront DNS host, the same generator that should be producing Distribution.DomainName, rather than echoing the emulator's bound listener authority. The emulator's reachability for that host is a separate concern from the form of the published field.
Traces: cloudfront.distribution-tenant-allow-takeover-moves-active-domain (AssertionError: unexpected RoutingEndpoint form: '127.0.0.1:33311'); cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused (AssertionError: unexpected RoutingEndpoint form: '127.0.0.1:33719').

Cause 2 of 2: TestFunction on runtime cloudfront-js-1.0 reports a ReferenceError whose message text is not AWS's.
AWS: Smithy — TestFunction returns TestResult.FunctionErrorMessage, "If the result of testing the function was an error, this field contains the error message." Recorded behavior: for code that references the Buffer global (absent from the cloudfront-js-1.0 runtime), AWS's FunctionErrorMessage is the fixed sentence "The CloudFront function associated with the CloudFront distribution is invalid or could not run. ReferenceError: " followed by the runtime's own diagnostic, which names the missing identifier IN DOUBLE QUOTES and the source line at which it was first used: '"Buffer" is not defined in 3'. Fixed text: 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. ReferenceError: "<identifier>" is not defined in <line>'. Variable parts taken from the submitted code: <identifier> is the undefined global the function referenced, <line> is the 1-based line number of its first use in FunctionCode (3 for the replayed program, whose first Buffer use is on line 3). FunctionOutput is the empty event object ({}) when the function errors.
Emulator: FunctionErrorMessage is 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. ReferenceError: Buffer is not defined' — the identifier is unquoted and the ' in <line>' suffix is missing entirely.
Why: the message is the only machine-visible diagnostic TestFunction gives a developer for a runtime-1.0 incompatibility. A client or CI gate that matches AWS's wording (or parses out the quoted identifier and the line number to point at the offending source line) finds neither, so it either reports no error detail or misclassifies the failure. It also hides the line-number information developers use to locate the unsupported API call.
Fix: the edge-function runtime/TestFunction error path for cloudfront-js-1.0 — the ReferenceError formatter must quote the undefined identifier and append ' in <line>' with the line of first reference, instead of passing the host JS engine's own bare 'X is not defined' text through.
Traces: cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1.

## Evidence
Cause 1 — check cloudfront.distribution-tenant-allow-takeover-moves-active-domain:
  assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
  AssertionError: unexpected RoutingEndpoint form: '127.0.0.1:33311'
  where _ROUTE_HOST = re.compile(r"^[a-z0-9]+(\.[a-z0-9-]+)+$")
Check cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused:
  AssertionError: unexpected RoutingEndpoint form: '127.0.0.1:33719'
  Expected: a CloudFront DNS name, e.g. d111111abcdef8.cloudfront.net (Smithy doc for ConnectionGroup.RoutingEndpoint).
  Actual: the emulator's listener authority, '<ip>:<port>' — no DNS labels, a numeric leading label and a port.

Cause 2 — check cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1:
  Expected FunctionErrorMessage: 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. ReferenceError: "Buffer" is not defined in 3'
  Actual   FunctionErrorMessage: 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. ReferenceError: Buffer is not defined'
  Difference: the identifier is not quoted and the ' in <first-use line>' suffix is absent. The runtime-2.0 half of the same check (Buffer.from(...) yielding base64/hex/length) passed, so only the runtime-1.0 refusal wording diverges.

## Steps to Reproduce
Cause 1:
1. Create an ACM-validated certificate for a delegated apex and create a distribution plus a distribution tenant for a name under it (CreateDistribution with a tenant-only config, then CreateDistributionTenant), letting CloudFront create the default connection group.
2. Read the tenant's connection group (GetConnectionGroup / the ConnectionGroup returned by CreateConnectionGroup) and inspect RoutingEndpoint.
3. Observe '127.0.0.1:<port>' instead of a <d-label>.cloudfront.net-form DNS name; the value cannot be used as a CNAME target or passed to GetConnectionGroupByRoutingEndpoint.

Cause 2:
1. CreateFunction with FunctionConfig.Runtime='cloudfront-js-1.0' and code whose line 3 references the Buffer global, e.g. `var bytes = Buffer.from(event.request.querystring.t.value, 'utf8');`.
2. Call TestFunction(Name=..., IfMatch=<ETag>, Stage='DEVELOPMENT', EventObject=<viewer-request event>).
3. Read TestResult.FunctionErrorMessage: the emulator omits the quotes around "Buffer" and the ' in 3' line suffix that AWS appends.
