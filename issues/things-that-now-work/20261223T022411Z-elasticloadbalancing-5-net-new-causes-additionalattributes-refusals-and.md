Issue-Source: trace-sweep-divergence
Issue-Trace: additional-attribute-key-value-grammar-and-length
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: additional-attribute-key-value-grammar-and-length elbclassic-create-load-balancer-validation-and-duplicate-name elbclassic-health-check-configuration-round-trip-and-validation elbclassic-listener-lifecycle-duplicate-and-idempotent-delete elbclassic-load-balancer-lifecycle-create-describe-delete elbclassic-policy-lifecycle-cookie-stickiness-and-generic-policy elbclassic-subnet-attach-detach-and-security-group-reassignment health-check-timeout-range-bounds
Issue-Shape-Id: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Key: elasticloadbalancing|ModifyLoadBalancerAttributes|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticloadbalancing|ModifyLoadBalancerAttributes|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|ModifyLoadBalancerAttributes|4xx->4xx|status
Issue-Key: elasticloadbalancing|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancerDescriptions.member.DNSName
Issue-Key: elasticloadbalancing|CreateLoadBalancer|2xx->2xx|$.CreateLoadBalancerResponse.CreateLoadBalancerResult.DNSName
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# elasticloadbalancing: 5 net-new causes - AdditionalAttributes refusals and DNSName minting diverge

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyLoadBalancerAttributes, CreateLoadBalancer, DescribeLoadBalancers

## Description
Five net-new root causes on the Classic ELB (elasticloadbalancing) surface, all found by replaying the wire corpus. Causes 1-3 are the three refusal paths of ModifyLoadBalancerAttributes.LoadBalancerAttributes.AdditionalAttributes; causes 4-5 are the DNSName the emulator mints for a classic load balancer, on the read path and on the create path. All five must be closed before this issue is submitted.

Cause 1 of 5: an UNKNOWN additional-attribute key is refused with the wrong error code and wording (ModifyLoadBalancerAttributes).
AWS: Smithy: ModifyLoadBalancerAttributes input LoadBalancerAttributes.AdditionalAttributes (list, @length max 10) of AdditionalAttribute{Key,Value}; AdditionalAttribute.Key doc names exactly one supported attribute, 'elb.http.desyncmitigationmode'. For a key that is well-formed (it satisfies Key's @length 0..256 and @pattern ^[a-zA-Z0-9.]+$) but is not a supported attribute name, AWS refuses the request as a query-protocol validation failure: HTTP 400, ErrorResponse.Error.Code 'ValidationError', Error.Message "Invalid AdditionalAttributes passed with key <key>". Fixed text: "Invalid AdditionalAttributes passed with key "; variable part: <key>, the rejected key taken verbatim from the request (here 'elb.http.desyncmitigationmodes'). AWS does NOT use the modeled LoadBalancerAttributeNotFound error for an unknown AdditionalAttributes key - that error covers a named top-level attribute, not a member of this list.
Emulator: answers HTTP 400 but with Error.Code 'LoadBalancerAttributeNotFound' and an emulator-authored Error.Message "There is no load balancer attribute named '<key>'; the supported additional attribute is 'elb.http.desyncmitigationmode'" - a sentence AWS never emits for this input.
Why: a client keyed on Error.Code sees a resource-shaped 'attribute not found' fault instead of a request-validation fault, so SDK error-type dispatch (LoadBalancerAttributeNotFoundException vs the generic validation error) selects the wrong branch and any retry/report logic keyed on ValidationError never fires; the message a caller surfaces to an operator is not AWS's.
Fix: the ModifyLoadBalancerAttributes validation step for AdditionalAttributes - classify an unsupported-but-well-formed key as the query ValidationError (400) with AWS's sentence, not as LoadBalancerAttributeNotFound.
Traces: additional-attribute-key-value-grammar-and-length#task#8.

Cause 2 of 5: an out-of-range DesyncMitigationMode VALUE is refused 409 InvalidConfigurationRequest instead of 400 ValidationError (ModifyLoadBalancerAttributes).
AWS: Smithy: AdditionalAttribute.Value @length 0..256, @pattern ^[a-zA-Z0-9.]+$; the Key doc fixes the legal values of 'elb.http.desyncmitigationmode' to monitor | defensive | strictest. Recorded behavior for a value that passes Value's own constraints but is none of those three: HTTP 400, Error.Code 'ValidationError', Error.Message "Invalid value '<value>' passed for AdditionalAttribute corresponding to DesyncMitigationMode." Fixed text: "Invalid value '" ... "' passed for AdditionalAttribute corresponding to DesyncMitigationMode."; variable part: <value>, the rejected value taken verbatim from the request. The modeled InvalidConfigurationRequestException (awsQueryError InvalidConfigurationRequest, httpError 409) is not the error AWS raises for this input.
Emulator: answers HTTP 409 with Error.Code 'InvalidConfigurationRequest' and the emulator-authored message 'elb.http.desyncmitigationmode must be one of ["monitor", "defensive", "strictest"]; got \'<value>\''.
Why: the status class itself diverges (400 client validation vs 409 conflict), so a client treats a permanently malformed request as a state conflict it may retry; the error code and message are both wrong, so SDK exception dispatch and operator-facing text are both wrong.
Fix: the ModifyLoadBalancerAttributes validation step - raise the query ValidationError (400) with AWS's wording for an out-of-enum DesyncMitigationMode value instead of the 409 InvalidConfigurationRequest path.
Traces: additional-attribute-key-value-grammar-and-length#task#10.

Cause 3 of 5: the constraint-violation report TRUNCATES the offending value instead of quoting it in full (ModifyLoadBalancerAttributes).
AWS: Smithy: AdditionalAttribute.Value @length max 256. A value longer than 256 characters is refused by the protocol's constraint report: HTTP 400, Error.Code 'ValidationError', Error.Message "1 validation error detected: Value '<value>' at 'loadBalancerAttributes.additionalAttributes.<n>.member.value' failed to satisfy constraint: Member must have length less than or equal to 256". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to 256"; variable parts: the rejected value QUOTED IN FULL exactly as submitted, and the member path with the submitted list index.
Emulator: emits the same skeleton but elides the value after ~250 characters and appends a synthetic marker, '...' followed by ' [257 bytes]', so the quoted value is not the submitted value. Status (400) and code (ValidationError) match; only the message body diverges.
Why: the constraint report is the contract for which value failed; a caller (or a human reading the log) cannot recover the rejected value, and any client asserting on AWS's message text mismatches. The byte-count annotation is emulator-invented text that appears in no AWS response.
Fix: the constraint-report serializer / validation message formatter shared by the query protocol - do not truncate or annotate the echoed value when rendering a @length violation.
Traces: additional-attribute-key-value-grammar-and-length#task#11.

Cause 4 of 5: DescribeLoadBalancers publishes a DNSName the emulator does not serve.
AWS: Smithy: DescribeLoadBalancers output LoadBalancerDescriptions[].DNSName (shape DNSName, plain string, no modeled constraints) - the form is recorded behavior only. A classic load balancer's DNSName is a resolvable host name with NO port, in the service's own DNS zone (an internal-scheme balancer is published under the 'internal-' prefixed name in the balancer's region, e.g. internal-<name>-<id>.<region>.elb.amazonaws.com). It is the address a client connects to and the target a CNAME is pointed at.
Emulator: returns a name ending in '.<region>.elb.localhost' with the emulator's listener PORT appended, e.g. 'internal-<name>-<id>.us-west-2.elb.localhost:33723'. The replay verdict is host_not_own: the emulator announced an authority other than the one it is reached on, and the '.localhost' label resolves nowhere for a client.
Why: a client that resolves or dials DNSName cannot reach the load balancer at all, and DNSName cannot be used as a CNAME target because a host:port string is not a DNS name. Every consumer of the balancer's address is broken, not just one assertion. (Note: the specific generated label, id and port in any one recording are per-run values and are not the requirement; the requirement is that the published name is portless and is a host the emulator actually serves.)
Fix: the DNSName composer in the load-balancer state/serializer shared by the describe path - publish a portless host under a domain the emulator answers for, in the balancer's scheme/region form.
Traces: elbclassic-create-load-balancer-validation-and-duplicate-name#task#5, plus 11 further steps in the same cluster (elbclassic-health-check-configuration-round-trip-and-validation#task#6 and #task#10, elbclassic-listener-lifecycle-duplicate-and-idempotent-delete#task#6 and #task#10, elbclassic-load-balancer-lifecycle-create-describe-delete#task#5, elbclassic-policy-lifecycle-cookie-stickiness-and-generic-policy#task#12, elbclassic-subnet-attach-detach-and-security-group-reassignment#task#9 and #task#13, health-check-timeout-range-bounds#task#6, #task#8 and #task#11).

Cause 5 of 5: CreateLoadBalancer returns the same unroutable DNSName on the create path.
AWS: Smithy: CreateLoadBalancer output CreateLoadBalancerResult.DNSName (shape DNSName, plain string) - form is recorded behavior only; the create response returns the same resolvable, portless DNS name the describe path later reports.
Emulator: returns 'internal-<name>-<id>.us-west-2.elb.localhost:41037' - same '.localhost' zone plus embedded listener port; replay verdict host_not_own.
Why: a caller that creates a balancer and immediately uses the returned DNSName (the normal flow - wire it into a CNAME, or dial it) gets an address that resolves nowhere; because the create and describe paths mint the name independently, fixing only the describe path would leave this response diverging.
Fix: the CreateLoadBalancer handler's response assembly must take the DNSName from the same corrected composer as the describe path, so one name is minted per balancer.
Traces: elbclassic-load-balancer-lifecycle-create-describe-delete#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 201 steps, 183 passed, 18 mismatched, score 91.0%.

Cause 1 - additional-attribute-key-value-grammar-and-length#task#8, ModifyLoadBalancerAttributes, expected status 400 / actual 400:
  $.ErrorResponse.Error.Code: expected 'ValidationError', got 'LoadBalancerAttributeNotFound'
  $.ErrorResponse.Error.Message: expected 'Invalid AdditionalAttributes passed with key elb.http.desyncmitigationmodes', got "There is no load balancer attribute named 'elb.http.desyncmitigationmodes'; the supported additional attribute is 'elb.http.desyncmitigationmode'"

Cause 2 - additional-attribute-key-value-grammar-and-length#task#10, ModifyLoadBalancerAttributes, expected status 400 / actual 409:
  status: expected 400, got 409
  $.ErrorResponse.Error.Code: expected 'ValidationError', got 'InvalidConfigurationRequest'
  $.ErrorResponse.Error.Message: expected "Invalid value '<256-plus-char value>' passed for AdditionalAttribute corresponding to DesyncMitigationMode.", got 'elb.http.desyncmitigationmode must be one of ["monitor", "defensive", "strictest"]; got \'<value>\''

Cause 3 - additional-attribute-key-value-grammar-and-length#task#11, ModifyLoadBalancerAttributes, expected 400 / actual 400:
  $.ErrorResponse.Error.Message: expected "1 validation error detected: Value '<value quoted in full>' at 'loadBalancerAttributes.additionalAttributes.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256", got the same sentence with the value cut short and annotated "... [257 bytes]"

Cause 4 - elbclassic-create-load-balancer-validation-and-duplicate-name#task#5 (+11 affected steps), DescribeLoadBalancers, 200/200:
  $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancerDescriptions.member.DNSName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-clb-8bd717b0-9684463081.us-west-2.elb.localhost:33723')

Cause 5 - elbclassic-load-balancer-lifecycle-create-describe-delete#task#4, CreateLoadBalancer, 200/200:
  $.CreateLoadBalancerResponse.CreateLoadBalancerResult.DNSName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-clb-a451cb52-6856528759.us-west-2.elb.localhost:41037')

Model citations: Smithy ModifyLoadBalancerAttributes input LoadBalancerAttributes (required) -> AdditionalAttributes (@length 0..10) -> AdditionalAttribute{Key,Value}, both @length 0..256 and @pattern ^[a-zA-Z0-9.]+$; Key doc names only 'elb.http.desyncmitigationmode' with values monitor|defensive|strictest. Modeled errors: AccessPointNotFoundException (LoadBalancerNotFound, 400), InvalidConfigurationRequestException (InvalidConfigurationRequest, 409), LoadBalancerAttributeNotFoundException (LoadBalancerAttributeNotFound, 400). DNSName is an unconstrained string shape.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture 'additional-attribute-key-value-grammar-and-length' step task#8 - ModifyLoadBalancerAttributes with LoadBalancerAttributes.AdditionalAttributes.member.1.Key = a well-formed but unsupported key (e.g. 'elb.http.desyncmitigationmodes'); observe Error.Code LoadBalancerAttributeNotFound instead of ValidationError.
3. Cause 2: same fixture step task#10 - AdditionalAttributes.member.1 with Key 'elb.http.desyncmitigationmode' and a Value outside monitor|defensive|strictest; observe HTTP 409 / InvalidConfigurationRequest instead of HTTP 400 / ValidationError.
4. Cause 3: same fixture step task#11 - the same member with a Value of 257 characters; observe the constraint report quoting a truncated value annotated '... [257 bytes]'.
5. Cause 4: replay fixture 'elbclassic-create-load-balancer-validation-and-duplicate-name' step task#5 (or any of the 11 other affected DescribeLoadBalancers steps) and read LoadBalancerDescriptions.member.DNSName; it ends '.elb.localhost' and carries a ':<port>'.
6. Cause 5: replay fixture 'elbclassic-load-balancer-lifecycle-create-describe-delete' step task#4 and read CreateLoadBalancerResult.DNSName; same unroutable form.
