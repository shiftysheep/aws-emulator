Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-modify-ip-pools-remove-value-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-modify-ip-pools-remove-value-enum remove-tags-key-length-bound describe-listener-certificates-page-size-on-live-listener
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|ModifyIpPools|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|RemoveTags|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|DescribeListenerCertificates|2xx->2xx|$.DescribeListenerCertificatesResponse.DescribeListenerCertificatesResult
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 8837eaddb071a81a5c0be7eceb110616f814512a

# elasticloadbalancing Query-protocol list serialization and constraint-violation messages diverge from AWS

> _Note: this issue was identified against the code base at commit `8837eaddb071a81a5c0be7eceb110616f814512a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyIpPools

## Description
3 causes, one surface: the ELBv2 AWS Query layer renders LIST-shaped values differently from AWS - both in the ValidationError message it builds when a list MEMBER violates a modeled constraint (it reports the indexed element path instead of AWS's list-level form) and in the response element it emits for an empty output list. Status and error code already match everywhere below; only the message text / element shape diverges. Related OPEN issues that do NOT cover these fixture steps: 20261023T060746Z-elasticloadbalancing-elbv2-trust-store-revocation-ca-bundle-target.md (version dispatch / InvalidAction; it already owns the DescribeTags 'more than 20 resources' and DescribeTargetHealth 'include' message steps, which are the SAME mechanism as causes 1-2 and should be fixed together) and 20261210T211237Z-elasticloadbalancing-describeloadbalancers-dnsname-is-a-host-port-pair.md.

Cause 1 of 3: ModifyIpPools rejects an out-of-enum RemoveIpamPools member with a per-element message instead of AWS's list-level message.
AWS: Smithy ModifyIpPools.RemoveIpamPools targets list<RemoveIpamPoolEnum> (sole modeled value: ipv4); ModifyIpPools models only LoadBalancerNotFoundException, so an unmodelled enum value is refused by the protocol validator as HTTP 400 ValidationError. The message template is fixed text "<N> validation error detected: Value '[" + the offending member values, comma-separated + "]' at '" + the input member's wire name + "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [" + the modeled enum values + "]]". Only the submitted values, the member name (here removeIpamPools) and the enum value set are variable.
Emulator: 400 with "1 validation error detected: Value 'ipv6' at 'removeIpamPools.1.member' failed to satisfy constraint: Member must satisfy enum value set: [ipv4]" - the value is not wrapped in '[...]', the path carries a synthetic '.1.member' index suffix instead of naming the list member, and the outer "Member must satisfy constraint: [...]" wrapper is dropped.
Why: clients and test suites that branch on or assert the AWS ValidationError text (and anything that parses the offending member path out of it) see a string AWS never emits, so a legitimately-rejected request is reported with the wrong member path.
Fix: the AWS Query constraint-violation message renderer for list members in the elasticloadbalancingv2 service crate, plus ModifyIpPools' input validation call into it.
Traces: elbv2-modify-ip-pools-remove-value-enum#task#1.

Cause 2 of 3: RemoveTags rejects an over-long tag key naming only the violated constraint, not the member's full constraint set.
AWS: Smithy RemoveTags.TagKeys targets list<TagKey>, whose member carries @length min 1 max 128 and @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$. A key longer than 128 characters is refused 400 ValidationError whose bracketed constraint list enumerates ALL of the member's modeled constraints in the order length-max, length-min, pattern: fixed text "1 validation error detected: Value '[" + the submitted keys + "]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$]". Only the key values inside '[...]' come from the request.
Emulator: 400 with "1 validation error detected: Value '<key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" - same indexed-path defect as cause 1, plus it lists only the constraint that actually failed instead of the member's whole constraint set.
Why: a client cannot learn the member's real constraint set from the refusal (AWS advertises the length floor and the pattern in the same message), and the member path it is told to correct does not exist in the request.
Fix: the same list-member violation renderer, plus RemoveTags' TagKeys validation so the renderer is handed the member's full constraint set.
Traces: remove-tags-key-length-bound#task#3 (cluster of 2: #task#3, #task#4).

Cause 3 of 3: DescribeListenerCertificates serializes an empty certificate page as an empty <Certificates/> element.
AWS: recorded behavior only - Smithy DescribeListenerCertificatesOutput declares Certificates (list<Certificate>) and NextMarker, neither required; the recording shows that when a page yields no certificates, DescribeListenerCertificatesResult carries NO Certificates child element at all.
Emulator: 200 with DescribeListenerCertificatesResult containing an empty Certificates element (expected the result element to have no children, got {'Certificates': ''}).
Why: a client diffing or XPath-ing the response sees a member AWS does not send, and 'Certificates present but empty' is not the same document as 'Certificates absent' for strict XML consumers.
Fix: the DescribeListenerCertificates output serializer in the elasticloadbalancingv2 crate - omit an empty output list rather than emitting an empty wrapper element.
Traces: describe-listener-certificates-page-size-on-live-listener#task#7 (cluster of 2: #task#7, #task#9).

## Evidence
All three causes replayed against the emulator booted from this checkout (corpus simparity-wire-aws-v1, 12 mismatched steps of 1618).
- elbv2-modify-ip-pools-remove-value-enum#task#1 ModifyIpPools: expected 400 message "1 validation error detected: Value '[ipv6]' at 'removeIpamPools' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [ipv4]]"; got 400 message "1 validation error detected: Value 'ipv6' at 'removeIpamPools.1.member' failed to satisfy constraint: Member must satisfy enum value set: [ipv4]". Diverging key: $.ErrorResponse.Error.Message.
- remove-tags-key-length-bound#task#3 (and #task#4) RemoveTags: expected 400 message "1 validation error detected: Value '[<129-char key>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$]"; got "1 validation error detected: Value '<129-char key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128". The key itself is request-derived (the recording used 'edge/' + 124 'q's); the fixed text is everything outside '[...]'. Diverging key: $.ErrorResponse.Error.Message.
- describe-listener-certificates-page-size-on-live-listener#task#7 (and #task#9) DescribeListenerCertificates: status 200 both sides; $.DescribeListenerCertificatesResponse.DescribeListenerCertificatesResult expected '' (no children), got {'Certificates': ''}.
- Same mechanism as causes 1-2, already owned by 20261023T060746Z-...: describe-input-list-bounds#task#2 DescribeTags (expected 'Cannot have more than 20 resources described', got 'ResourceArns can name at most 20 resources in a single call, got 21') and elbv2-describe-target-health-include-option-enum#task#11/#12 DescribeTargetHealth include enum.

## Steps to Reproduce
1. Boot the emulator from this checkout and sign for service 'elasticloadbalancing'.
2. Cause 1: POST 'Action=ModifyIpPools&Version=2015-12-01&LoadBalancerArn=<an existing ALB ARN>&RemoveIpamPools.member.1=ipv6'. Observe the 400 ValidationError message names 'removeIpamPools.1.member' and omits the '[...]' value wrapper and the 'Member must satisfy constraint: [...]' wrapper.
3. Cause 2: POST 'Action=RemoveTags&Version=2015-12-01&ResourceArns.member.1=<an existing ELBv2 resource ARN>&TagKeys.member.1=<a 129-character key>'. Observe the message names 'tagKeys.1.member' and lists only the length-max constraint instead of AWS's full bracketed constraint set.
4. Cause 3: POST 'Action=DescribeListenerCertificates&Version=2015-12-01&ListenerArn=<a listener with no additional certificates>&PageSize=<1..400>'. Observe an empty <Certificates/> element inside DescribeListenerCertificatesResult where AWS emits none.
5. Re-replay the fixture steps named in Issue-Step and Issue-Trace-Ids.
