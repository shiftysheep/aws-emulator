Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-web-acl-block-custom-response-header-value-line-break
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-web-acl-block-custom-response-header-value-line-break wafv2-managed-rule-group-and-marketplace-product-discovery
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CheckCapacity|4xx->2xx|$.__type
Issue-Key: wafv2|CheckCapacity|4xx->2xx|$.message
Issue-Key: wafv2|CheckCapacity|4xx->2xx|status
Issue-Key: wafv2|ListAvailableManagedRuleGroupVersions|2xx->2xx|$.NextMarker
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: bab69719bb4662becb694befccdd735a690e4638

# wafv2: 2 net-new causes - CheckCapacity skips the custom-response header pattern check and ListAvailableManagedRuleGroupVersions omits NextMarker

> _Note: this issue was identified against the code base at commit `bab69719bb4662becb694befccdd735a690e4638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckCapacity

## Description
2 net-new causes in the wafv2 emulator, both response-content divergences on operations the emulator otherwise serves. A fixer must close BOTH before submitting.

Cause 1 of 2: CheckCapacity accepts a rule whose Block action carries a custom-response header value containing a line break, and answers 200 with a capacity figure instead of refusing the request.
AWS: Smithy (com.amazonaws.wafv2#AWSWAF_20190729): CheckCapacity takes required members Scope and Rules; CustomHTTPHeader.Value targets CustomHTTPHeaderValue with @length min 1 max 255 and @pattern ".*", and is reachable from Rules[].Action.Block.CustomResponse.ResponseHeaders[].Value. AWS applies these member patterns as an anchored full match in which `.` excludes line terminators, so ANY value containing a newline fails the pattern. CheckCapacity validates the request shape before it computes capacity, so AWS refuses with HTTP 400, __type 'ValidationException' and the message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: .*". Fixed text of that message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: .*". Variable parts come from the request: the rejected value echoed exactly as sent (line break included) and the member path with 1-based list indices, e.g. rules.1.member.action.block.customResponse.responseHeaders.1.member.value.
Emulator: answers HTTP 200 with a Capacity body - no __type and no message at all.
Why: CheckCapacity is the pre-flight call a client makes before CreateWebACL/UpdateWebACL. A client whose header value was built by concatenating lines (a common templating bug) gets a clean capacity answer from the emulator, concludes the rule set is well formed, and only discovers on the first real deploy that AWS refuses the identical payload - the exact failure CheckCapacity exists to surface early.
Fix: the CheckCapacity handler's request validation - it must run the same shared string-member @pattern validation the Create/Update paths need, over the whole Rules closure (every custom request/response handling header value), before any capacity computation.
Note: the open issue 20261229T163715Z-wafv2-accepts-header-and-regex-values-containing-line.md covers the SAME root fault on CreateWebACL, UpdateWebACL and CreateRegexPatternSet, and owns task#1/task#3 of this very fixture; it does NOT cover CheckCapacity, whose cluster came back with no owner, so this cause is filed separately and should be fixed on the CheckCapacity path too.
Traces: wafv2-web-acl-block-custom-response-header-value-line-break#task#2.

Cause 2 of 2: ListAvailableManagedRuleGroupVersions returns no NextMarker, so the response carries no pagination token at all.
AWS: Smithy: ListAvailableManagedRuleGroupVersionsResponse has members Versions, CurrentDefaultVersion and NextMarker (target NextMarker, @length min 1 max 256, @pattern "\\S"), documented as "When you request a list of objects with a Limit setting, if the number of objects that are still available for retrieval exceeds the limit, WAF returns a NextMarker value in the response. To retrieve the next batch of objects, provide the marker from the prior call in your next request." Recorded behavior: for a managed rule group listing, AWS populates NextMarker with the version key of the last entry it returned in the page (the recording shows the token for that rule group's final listed version), i.e. the member is present and non-empty, and the client's loop terminates on an empty Versions page rather than on a missing marker.
Emulator: omits NextMarker entirely from the ListAvailableManagedRuleGroupVersions response body (member absent / None), while Versions is served.
Why: a paginating client built on the marker contract gets no continuation token, so it cannot request a second page and silently treats the first page as the complete version list; a client that round-trips the marker back in as NextMarker has nothing to send, and any code asserting the member's presence (or relying on botocore's paginator, which keys on the output token) breaks against the emulator while working against AWS.
Fix: the ListAvailableManagedRuleGroupVersions handler/serializer - populate the output NextMarker from the paging state (the key of the last version emitted in the page) instead of leaving the member unset; honour the request's NextMarker/Limit as the page cursor.
Traces: wafv2-managed-rule-group-and-marketplace-product-discovery#task#2.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true (/__admin/health 200, data listener accepting), 196 fixtures replayed, 996/1036 steps passed, 40 mismatched, 13 divergence clusters. Eleven clusters carry an owned_by (already-filed issues); the two below came back with empty stub_path AND empty owned_by, i.e. net-new.

Cause 1 - fixture wafv2-web-acl-block-custom-response-header-value-line-break, step task#2, operation CheckCapacity, verdict mismatch, divergence_key wafv2|CheckCapacity|status=400->200|keys=$.__type,$.message,status:
  expected: status 400, $.__type 'ValidationException', $.message "1 validation error detected: Value 'blocked\nby rule' at 'rules.1.member.action.block.customResponse.responseHeaders.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"
  actual:   status 200, $.__type missing (None), $.message missing (None)
The literal 'blocked\nby rule' and the index 1 are the recording's own input; the requirement is that ANY custom-response header value containing a line terminator is refused with the message template above, echoing the value as sent and the member path of the offending element.

Cause 2 - fixture wafv2-managed-rule-group-and-marketplace-product-discovery, step task#2, operation ListAvailableManagedRuleGroupVersions, verdict mismatch, divergence_key wafv2|ListAvailableManagedRuleGroupVersions|status=200->200|keys=$.NextMarker:
  expected: status 200 with $.NextMarker present ('Version_1.0' for the rule group in the recording)
  actual:   status 200 with $.NextMarker missing (None)
'Version_1.0' is the recording's own version key; the requirement is that the member is present and carries the page's continuation token, not that literal string.

Both operations answered on the data listener with a 200/400 HTTP response, so neither is a transport, TLS or bootstrap failure - each is a response-content divergence the emulator itself produced. wafv2 is bootstrapped (no pending bootstrap issue for it).

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, and point a botocore wafv2 client at its data listener.
2. Cause 1: call CheckCapacity(Scope='REGIONAL', Rules=[{'Name': 'r1', 'Priority': 1, 'Statement': {...}, 'Action': {'Block': {'CustomResponse': {'ResponseCode': 403, 'ResponseHeaders': [{'Name': 'reason', 'Value': 'blocked\nby rule'}]}}}, 'VisibilityConfig': {...}}]).
   Emulator: HTTP 200 with a Capacity body. AWS: HTTP 400, __type 'ValidationException', message "1 validation error detected: Value 'blocked\nby rule' at 'rules.1.member.action.block.customResponse.responseHeaders.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: .*".
3. Cause 2: call ListAvailableManagedRuleGroupVersions(VendorName='AWS', Name=<a managed rule group the emulator serves>, Scope='REGIONAL').
   Emulator: 200 with Versions and CurrentDefaultVersion but NO NextMarker key. AWS: 200 with NextMarker set to the page's continuation token (the recording shows the last listed version key).
4. Re-replay wafv2-web-acl-block-custom-response-header-value-line-break#task#2 and wafv2-managed-rule-group-and-marketplace-product-discovery#task#2 from corpus simparity-wire-aws-v1 to confirm both causes are closed.
