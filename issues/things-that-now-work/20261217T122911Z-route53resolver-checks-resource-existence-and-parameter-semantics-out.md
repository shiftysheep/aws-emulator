Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-update-resolver-endpoint-name-pattern-mismatch
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-update-resolver-endpoint-name-pattern-mismatch route53resolver-associate-endpoint-ip-address-ip-length-bound route53resolver-update-resolver-endpoint-ip-address-count-bound route53resolver-batch-delete-firewall-rule-qtype-length-bound
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->4xx|$.__type
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|4xx->4xx|$.Message
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|4xx->4xx|$.__type
Issue-Key: route53resolver|BatchDeleteFirewallRule|2xx->2xx|$.DeleteErrors[*].Code
Issue-Key: route53resolver|BatchDeleteFirewallRule|2xx->2xx|$.DeleteErrors[*].Message
Issue-Related: 20261210T031544Z-route53resolver-endpoint-and-rule-update-refusals-are-missing.md
Issue-Related: 20261217T122911Z-route53resolver-validation-messages-abbreviate-the-echoed-input-value.md
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53resolver checks resource existence and parameter semantics out of AWS's error precedence order

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResolverEndpoint

## Description
SHARED FAULT: Route 53 Resolver evaluates a request in a fixed order — (1) shape/constraint validation of the input members, raising `ValidationException`; (2) existence of the resources the request names, raising `ResourceNotFoundException` with an RSLVR code; (3) semantic/business checks on the parameters, raising `InvalidParameterException` with an RSLVR code. The emulator does not use that order: it runs its semantic parameter checks BEFORE the existence check, and runs the existence check BEFORE shape validation. The result is the wrong `__type` and the wrong RSLVR-coded message on requests that are invalid in more than one way, which is exactly how a client distinguishes "you asked about something that isn't there" from "your parameters are wrong". FOUR causes; all must be closed.

Cause 1 of 4 — UpdateResolverEndpoint: shape validation must precede the existence check.
AWS: Smithy: ResolverEndpoint `Name` targets a shape constrained by pattern `^(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)$`. An all-digit Name on a resolver-endpoint id that does not exist is refused by the pattern first: HTTP 400, `__type` = `ValidationException`, message `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)`. Fixed text = the whole sentence except `<name>`, which is the Name from the request.
Emulator: HTTP 400 with `__type` = `ResourceNotFoundException` and Message `[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.` — it resolved the endpoint id first and never reached the pattern check.
Why: a client validating input handling sees a not-found error for a request whose parameters AWS rejects; retry/branch logic keyed on `ValidationException` vs `ResourceNotFoundException` takes the wrong branch, and a caller that creates-then-retries on not-found loops.
Fix: UpdateResolverEndpoint's handler — move input shape/constraint validation ahead of the state lookup.
Traces: route53resolver-update-resolver-endpoint-name-pattern-mismatch#task#1 (cluster also covers #task#3).

Cause 2 of 4 — UpdateResolverEndpoint: the existence check must precede the IP-address-count check.
AWS: recorded behavior only: with more IP addresses than the endpoint limit AND a resolver-endpoint id that does not exist, the answer is HTTP 400, `__type` = `ResourceNotFoundException`, Message `[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.` — fixed text apart from the id, which is quoted from the request.
Emulator: HTTP 400 with `__type` = `InvalidParameterException` and Message `UpdateIpAddresses accepts at most 20 IP addresses, the most one Resolver endpoint holds` — a semantic check that AWS does not reach, and a message with no RSLVR code at all.
Why: the caller is told its parameters are bad when the resource it named is absent; the absent resource is never surfaced.
Fix: UpdateResolverEndpoint's handler — run the endpoint lookup before the per-request IP-count check.
Traces: route53resolver-update-resolver-endpoint-ip-address-count-bound#task#1.

Cause 3 of 4 — AssociateResolverEndpointIpAddress: the existence check must precede the IpAddress member checks.
AWS: recorded behavior only: with an out-of-bounds IpAddress AND a resolver-endpoint id that does not exist, the answer is HTTP 400, `__type` = `ResourceNotFoundException`, Message `[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.`
Emulator: HTTP 400 with `__type` = `InvalidParameterException` and Message `[RSLVR-00403] Subnet ID cannot be empty.`
Why: as cause 2, and the emulator additionally reports a subnet complaint for a request whose subnet AWS never inspects.
Fix: AssociateResolverEndpointIpAddress's handler — endpoint lookup before IpAddress member validation.
Traces: route53resolver-associate-endpoint-ip-address-ip-length-bound#task#1 (cluster also covers #task#3).

Cause 4 of 4 — BatchDeleteFirewallRule: per-entry Qtype validation must precede locating the rule.
AWS: Smithy: FirewallRule.Qtype is length-bounded 1..16. A batch entry whose Qtype is invalid is reported inside the HTTP 200 body as `DeleteErrors[<n>].Code` = `ValidationException` with `DeleteErrors[<n>].Message` = `[RSLVR-02043] The Qtype is not valid.` — entirely fixed text, no values interpolated.
Emulator: HTTP 200 as expected, but `DeleteErrors[0].Code` = `ResourceNotFoundException` and Message `[RSLVR-02004] Can't locate the rule for the Firewall rule group ID: "<rule group id>" and Firewall domain list ID "<domain list id>".` — it attempted the rule lookup with the invalid Qtype and reported the miss.
Why: a batch caller distinguishing "this entry was malformed" from "this rule is already gone" mis-classifies every malformed entry as already-deleted and silently drops it.
Fix: BatchDeleteFirewallRule's per-entry validation — validate Qtype before the rule lookup and emit the RSLVR-02043 ValidationException entry.
Traces: route53resolver-batch-delete-firewall-rule-qtype-length-bound#task#6.

Related but NOT covering: open issue 20261210T031544Z-route53resolver-endpoint-and-rule-update-refusals-are-missing.md owns the UpdateResolverRule SYSTEM-rule refusals (different replay keys) and does not carry any key above; 20261216T223040Z-route53resolver-firewall-rule-selectors-are-mishandled-firewalldomainlistid-is.md concerns Qtype being ignored as a SELECTOR, not the Qtype validation precedence in cause 4; 20261216T223040Z-route53resolver-refusal-messages-are-emulator-authored-autoallowlist-and.md concerns refusal wording generally. None of them carries the replay keys listed here.

## Evidence
- route53resolver-update-resolver-endpoint-name-pattern-mismatch#task#1 (and #task#3): expected 400 `$.__type`='ValidationException', `$.message`="1 validation error detected: Value '40960' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)"; actual 400 `$.__type`='ResourceNotFoundException', message '[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.'
- route53resolver-update-resolver-endpoint-ip-address-count-bound#task#1: expected 400 `$.__type`='ResourceNotFoundException', `$.Message`='[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.'; actual 400 `$.__type`='InvalidParameterException', `$.Message`='UpdateIpAddresses accepts at most 20 IP addresses, the most one Resolver endpoint holds'.
- route53resolver-associate-endpoint-ip-address-ip-length-bound#task#1 (and #task#3): expected 400 `$.__type`='ResourceNotFoundException', `$.Message`='[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.'; actual 400 `$.__type`='InvalidParameterException', `$.Message`='[RSLVR-00403] Subnet ID cannot be empty.'
- route53resolver-batch-delete-firewall-rule-qtype-length-bound#task#6: both 200; expected `$.DeleteErrors[0].Code`='ValidationException' and `$.DeleteErrors[0].Message`='[RSLVR-02043] The Qtype is not valid.'; actual Code='ResourceNotFoundException', Message='[RSLVR-02004] Can\u2019t locate the rule for the Firewall rule group ID: "<id>" and Firewall domain list ID "<id>".'
Smithy reference: ResolverEndpoint/FirewallRule `Name` pattern ^(?!^[0-9]+$)([a-zA-Z0-9\-_' ']+)$; FirewallRule.Qtype @length min 1 max 16.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Representative: replay fixture `route53resolver-update-resolver-endpoint-name-pattern-mismatch`, step `task#1` — UpdateResolverEndpoint with an all-digit Name against a resolver-endpoint id that does not exist. Observe ResourceNotFoundException/RSLVR-00501 where AWS returns ValidationException with the name-pattern message.
3. Replay `route53resolver-update-resolver-endpoint-ip-address-count-bound#task#1` (UpdateResolverEndpoint, >20 IP addresses, non-existent endpoint id) and `route53resolver-associate-endpoint-ip-address-ip-length-bound#task#1` (AssociateResolverEndpointIpAddress, out-of-bounds IpAddress, non-existent endpoint id): both return InvalidParameterException instead of ResourceNotFoundException/RSLVR-00501.
4. Replay `route53resolver-batch-delete-firewall-rule-qtype-length-bound#task#6` (BatchDeleteFirewallRule with an invalid Qtype) and inspect DeleteErrors[0].Code/Message.
