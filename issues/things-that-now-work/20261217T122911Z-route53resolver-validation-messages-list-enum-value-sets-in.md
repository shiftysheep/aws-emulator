Issue-Source: trace-sweep-divergence
Issue-Trace: list-resolver-query-log-configs-sort-order-outside-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-resolver-query-log-configs-sort-order-outside-enum route53resolver-create-firewall-rule-action-and-block-response-enum-edges route53resolver-list-firewall-rule-group-associations-status-outside-enum-rejected route53resolver-list-query-log-config-associations-sort-order-outside-enum-rejected route53resolver-query-log-assoc-list-sort-order-enum-edge route53resolver-update-firewall-config-fail-open-outside-enum route53resolver-update-firewall-domains-operation-outside-enum route53resolver-update-firewall-rule-action-and-block-response-outside-enum
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListResolverQueryLogConfigs|4xx->4xx|$.message
Issue-Key: route53resolver|CreateFirewallRule|4xx->4xx|$.message
Issue-Key: route53resolver|ListFirewallRuleGroupAssociations|4xx->4xx|$.message
Issue-Key: route53resolver|ListResolverQueryLogConfigAssociations|4xx->4xx|$.message
Issue-Key: route53resolver|UpdateFirewallConfig|4xx->4xx|$.message
Issue-Key: route53resolver|UpdateFirewallDomains|4xx->4xx|$.message
Issue-Key: route53resolver|UpdateFirewallRule|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53resolver validation messages list enum value sets in the wrong order

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResolverQueryLogConfigs

## Description
SHARED FAULT: when a request carries a value outside a modelled enum, Route 53 Resolver answers HTTP 400 `ValidationException` with the message `1 validation error detected: Value '<supplied value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<members>]`. The fixed text of that message and the member path are correct in the emulator; the bracketed member list is not. AWS emits the member list in a fixed per-enum order that the recordings capture, and the emulator instead emits it in its own (declaration/alphabetical) order. The error message is a requirement, so every one of these responses is wrong in the only part of the message a client can read. There are SEVEN causes, one per enum, and they must all be closed.

Cause 1 of 7 — ListResolverQueryLogConfigs, member `sortOrder`.
AWS: recorded behavior only for the ordering (Smithy names the members but not the order used in the message): HTTP 400, `ValidationException`, message `1 validation error detected: Value '<sortOrder>' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]`. Fixed text = everything but `<sortOrder>`; the only variable part is the rejected value taken from the request.
Emulator: same status and code, but the set is rendered `[ASCENDING, DESCENDING]`.
Why: a client that parses the advertised value set, or that diffs the message against AWS, sees a set AWS never emits.
Fix: the shared enum-validation message builder used by this operation's input validation — it must carry a per-enum ordered member list rather than re-deriving the order from the enum definition.
Traces: list-resolver-query-log-configs-sort-order-outside-enum#task#1.

Cause 2 of 7 — ListResolverQueryLogConfigAssociations, member `sortOrder`.
AWS: recorded behavior only: `... at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]`.
Emulator: `[ASCENDING, DESCENDING]`.
Why: as cause 1.
Fix: this operation's input validation / the shared enum-message builder.
Traces: route53resolver-list-query-log-config-associations-sort-order-outside-enum#task#5 (cluster also covers route53resolver-query-log-assoc-list-sort-order-enum-edge#task#1 and #task#2).

Cause 3 of 7 — CreateFirewallRule, member `blockResponse`.
AWS: Smithy: FirewallRule.BlockResponse targets enum `BlockResponse` (NODATA, NXDOMAIN, OVERRIDE); recorded message order is `[NODATA, OVERRIDE, NXDOMAIN]`, i.e. NOT the model's declaration order. Message: `1 validation error detected: Value '<blockResponse>' at 'blockResponse' failed to satisfy constraint: Member must satisfy enum value set: [NODATA, OVERRIDE, NXDOMAIN]`.
Emulator: `[NODATA, NXDOMAIN, OVERRIDE]`.
Why: as cause 1; this is the clearest proof that the order cannot be derived from the model and must be stored per enum.
Fix: CreateFirewallRule input validation / the shared enum-message builder.
Traces: route53resolver-create-firewall-rule-action-and-block-response-enum-edges#task#4.

Cause 4 of 7 — UpdateFirewallRule, member `blockResponse`.
AWS: as cause 3, `[NODATA, OVERRIDE, NXDOMAIN]`.
Emulator: `[NODATA, NXDOMAIN, OVERRIDE]`.
Why: as cause 1.
Fix: UpdateFirewallRule input validation.
Traces: route53resolver-update-firewall-rule-action-and-block-response-outside-enum#task#5.

Cause 5 of 7 — ListFirewallRuleGroupAssociations, member `status`.
AWS: recorded behavior only: `... at 'status' failed to satisfy constraint: Member must satisfy enum value set: [UPDATING, DELETING, COMPLETE]`.
Emulator: `[COMPLETE, DELETING, UPDATING]` (alphabetical).
Why: as cause 1.
Fix: ListFirewallRuleGroupAssociations input validation.
Traces: route53resolver-list-firewall-rule-group-associations-status-outside-enum-rejected#task#3.

Cause 6 of 7 — UpdateFirewallConfig, member `firewallFailOpen`.
AWS: recorded behavior only: `... at 'firewallFailOpen' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, USE_LOCAL_RESOURCE_SETTING, DISABLED]`.
Emulator: `[ENABLED, DISABLED, USE_LOCAL_RESOURCE_SETTING]`.
Why: as cause 1.
Fix: UpdateFirewallConfig input validation.
Traces: route53resolver-update-firewall-config-fail-open-outside-enum#task#2 (cluster also covers #task#3).

Cause 7 of 7 — UpdateFirewallDomains, member `operation`.
AWS: recorded behavior only: `... at 'operation' failed to satisfy constraint: Member must satisfy enum value set: [ADD, REMOVE, DENY, REPLACE]`.
Emulator: `[ADD, REMOVE, REPLACE, DENY]`.
Why: as cause 1.
Fix: UpdateFirewallDomains input validation.
Traces: route53resolver-update-firewall-domains-operation-outside-enum#task#2.

Related but NOT covering: the open issue 20261216T223040Z-route53resolver-refusal-messages-are-emulator-authored-autoallowlist-and.md concerns RSLVR-coded refusals authored by the emulator; it does not carry any of the replay keys above and does not cover the enum-value-set ordering in `ValidationException` messages.

## Evidence
Per-cause expected vs actual, all HTTP 400 / ValidationException, diverging only in `$.message`:
- list-resolver-query-log-configs-sort-order-outside-enum#task#1 — expected "1 validation error detected: Value 'SIDEWAYS' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]"; actual "... [ASCENDING, DESCENDING]".
- route53resolver-list-query-log-config-associations-sort-order-outside-enum-rejected#task#5 — expected "... Value 'DESC' at 'sortOrder' ... [DESCENDING, ASCENDING]"; actual "... [ASCENDING, DESCENDING]". Same cluster: route53resolver-query-log-assoc-list-sort-order-enum-edge#task#1, #task#2.
- route53resolver-create-firewall-rule-action-and-block-response-enum-edges#task#4 — expected "... Value 'REFUSED' at 'blockResponse' ... [NODATA, OVERRIDE, NXDOMAIN]"; actual "... [NODATA, NXDOMAIN, OVERRIDE]".
- route53resolver-update-firewall-rule-action-and-block-response-outside-enum#task#5 — expected "... Value 'REFUSED' at 'blockResponse' ... [NODATA, OVERRIDE, NXDOMAIN]"; actual "... [NODATA, NXDOMAIN, OVERRIDE]".
- route53resolver-list-firewall-rule-group-associations-status-outside-enum-rejected#task#3 — expected "... Value 'CREATING' at 'status' ... [UPDATING, DELETING, COMPLETE]"; actual "... [COMPLETE, DELETING, UPDATING]".
- route53resolver-update-firewall-config-fail-open-outside-enum#task#2 (and #task#3) — expected "... Value 'OPEN' at 'firewallFailOpen' ... [ENABLED, USE_LOCAL_RESOURCE_SETTING, DISABLED]"; actual "... [ENABLED, DISABLED, USE_LOCAL_RESOURCE_SETTING]".
- route53resolver-update-firewall-domains-operation-outside-enum#task#2 — expected "... Value 'APPEND' at 'operation' ... [ADD, REMOVE, DENY, REPLACE]"; actual "... [ADD, REMOVE, REPLACE, DENY]".
Smithy reference: FirewallRule.BlockResponse -> enum BlockResponse with members NODATA, NXDOMAIN, OVERRIDE, confirming the AWS message order is not the model declaration order.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. For the representative, replay fixture `list-resolver-query-log-configs-sort-order-outside-enum`, step `task#1`: call ListResolverQueryLogConfigs with SortOrder='SIDEWAYS'.
3. Observe HTTP 400 ValidationException whose `message` ends `enum value set: [ASCENDING, DESCENDING]` instead of `[DESCENDING, ASCENDING]`.
4. Repeat for each other cause by replaying the fixture#step listed in trace_ids and comparing the bracketed member list to the recorded one.
