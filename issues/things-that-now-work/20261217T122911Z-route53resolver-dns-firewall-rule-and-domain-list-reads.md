Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-auto-allowlist-rule-domain-views
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-auto-allowlist-rule-domain-views route53resolver-list-firewall-rule-domains-sort-by-outside-enum route53resolver-import-firewall-domains-operation-outside-replace-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|CreateFirewallRule|2xx->2xx|$.FirewallRule.FirewallDomainRedirectionAction
Issue-Key: route53resolver|ListFirewallRules|2xx->2xx|$.FirewallRules[*].FirewallDomainRedirectionAction
Issue-Key: route53resolver|DeleteFirewallRule|2xx->2xx|$.FirewallRule.FirewallDomainRedirectionAction
Issue-Key: route53resolver|GetFirewallDomainList|2xx->2xx|$.FirewallDomainList.CreatorRequestId
Issue-Key: route53resolver|GetFirewallDomainList|2xx->2xx|$.FirewallDomainList.StatusMessage
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53resolver DNS Firewall rule and domain-list reads omit or misreport modeled response fields

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewallRule

## Description
SHARED FAULT: the emulator's DNS Firewall rule and domain-list projections do not carry the modelled members AWS returns. Every one of these is an HTTP 200 whose body is missing a member or carries a value the emulator invented in place of the one AWS serves, so a client reading back what it just wrote gets a different object. FIVE causes; all must be closed.

Cause 1 of 5 — CreateFirewallRule omits FirewallRule.FirewallDomainRedirectionAction.
AWS: Smithy: FirewallRule.FirewallDomainRedirectionAction targets enum `FirewallDomainRedirectionAction` with values INSPECT_REDIRECTION_DOMAIN and TRUST_REDIRECTION_DOMAIN, documented "INSPECT_REDIRECTION_DOMAIN: (Default) inspects all domains in the redirection chain". When the request omits the member, AWS stores the default and returns `FirewallRule.FirewallDomainRedirectionAction` = `INSPECT_REDIRECTION_DOMAIN` in the 200 body.
Emulator: HTTP 200 with the member absent from `$.FirewallRule` entirely.
Why: a client that reads the redirection policy off the create response (or renders it in a console/IaC diff) sees it as unset and will either re-write the rule on every reconcile or treat redirection inspection as disabled.
Fix: CreateFirewallRule's handler/state — apply the documented default when the member is absent from the input, and the FirewallRule serializer must emit it.
Traces: route53resolver-auto-allowlist-rule-domain-views#task#2.

Cause 2 of 5 — ListFirewallRules omits FirewallRules[].FirewallDomainRedirectionAction.
AWS: as cause 1; every element of `FirewallRules` carries the member, defaulting to INSPECT_REDIRECTION_DOMAIN.
Emulator: HTTP 200 with the member absent from each `$.FirewallRules[<n>]`.
Why: the listing disagrees with AWS for the same rule, so paging over rules to audit redirection policy returns nothing to audit.
Fix: the shared FirewallRule serializer used by ListFirewallRules (same projection as cause 1).
Traces: route53resolver-auto-allowlist-rule-domain-views#task#3 (cluster also covers route53resolver-list-firewall-rule-domains-sort-by-outside-enum#task#6).

Cause 3 of 5 — DeleteFirewallRule omits FirewallRule.FirewallDomainRedirectionAction.
AWS: as cause 1; the delete response echoes the deleted rule including the member.
Emulator: HTTP 200 with the member absent from `$.FirewallRule`.
Why: the last view a client gets of the rule it deleted is incomplete, breaking delete-then-restore flows that replay the returned object.
Fix: the shared FirewallRule serializer (same projection as causes 1 and 2).
Traces: route53resolver-auto-allowlist-rule-domain-views#task#8.

Cause 4 of 5 — GetFirewallDomainList returns a generated resource id in FirewallDomainList.CreatorRequestId.
AWS: Smithy: FirewallDomainList.CreatorRequestId targets `CreatorRequestId` (@length 1..255), documented "A unique string defined by you to identify the request". The member therefore echoes the caller-supplied CreatorRequestId from the create request verbatim; it is a request value, never a service-generated id.
Emulator: HTTP 200 with `$.FirewallDomainList.CreatorRequestId` set to an emulator-generated resource id of the form `rslvr-ftp-<hex>` instead of the string the caller supplied.
Why: CreatorRequestId is the idempotency token — a client that compares the read-back token with the one it sent concludes a different request created the list, and retry de-duplication keyed on it cannot work.
Fix: FirewallDomainList state — persist the caller's CreatorRequestId at create time and have the GetFirewallDomainList projection return it rather than substituting a generated id.
Traces: route53resolver-auto-allowlist-rule-domain-views#task#6.

Cause 5 of 5 — GetFirewallDomainList reports the update StatusMessage after an import.
AWS: Smithy: FirewallDomainList.StatusMessage targets `StatusMessage` (@length 0..255), "Additional information about the status of the list". Recorded behavior: after a successful ImportFirewallDomains the member reads `Successfully imported the domain from provided file.` — entirely fixed text with no interpolated values; it is distinct from the message a plain UpdateFirewallDomains leaves behind.
Emulator: HTTP 200 with `$.FirewallDomainList.StatusMessage` = `Finished domain list update`, i.e. the generic update message, for a list whose last mutation was an import.
Why: a client polling the domain list after an import cannot tell an import completion from an ordinary update, and the message text itself does not match AWS.
Fix: ImportFirewallDomains' handler/state — record the import-specific status message on the domain list so the GetFirewallDomainList projection serves it.
Traces: route53resolver-import-firewall-domains-operation-outside-replace-rejected#task#7.

Related but NOT covering: open issue 20261213T105401Z-route53resolver-createfirewallrule-echoes-blockoverridedomain-verbatim-instead-of-canonicalizing.md concerns CreateFirewallRule's BlockOverrideDomain canonicalization, a different member, and carries none of the replay keys above.

## Evidence
All five are HTTP 200 on both sides; the divergence is in the body.
- route53resolver-auto-allowlist-rule-domain-views#task#2 (CreateFirewallRule): `$.FirewallRule.FirewallDomainRedirectionAction` expected 'INSPECT_REDIRECTION_DOMAIN', actual missing (None).
- route53resolver-auto-allowlist-rule-domain-views#task#3 (ListFirewallRules; cluster also route53resolver-list-firewall-rule-domains-sort-by-outside-enum#task#6): `$.FirewallRules[0].FirewallDomainRedirectionAction` expected 'INSPECT_REDIRECTION_DOMAIN', actual missing (None).
- route53resolver-auto-allowlist-rule-domain-views#task#8 (DeleteFirewallRule): `$.FirewallRule.FirewallDomainRedirectionAction` expected 'INSPECT_REDIRECTION_DOMAIN', actual missing (None).
- route53resolver-auto-allowlist-rule-domain-views#task#6 (GetFirewallDomainList): `$.FirewallDomainList.CreatorRequestId` expected the caller-supplied token recorded for that create, actual an emulator-generated id of the form 'rslvr-ftp-<hex>'.
- route53resolver-import-firewall-domains-operation-outside-replace-rejected#task#7 (GetFirewallDomainList): `$.FirewallDomainList.StatusMessage` expected 'Successfully imported the domain from provided file.', actual 'Finished domain list update'.
Smithy reference: enum FirewallDomainRedirectionAction values [INSPECT_REDIRECTION_DOMAIN, TRUST_REDIRECTION_DOMAIN] with INSPECT_REDIRECTION_DOMAIN documented as the default; FirewallDomainList.CreatorRequestId -> CreatorRequestId @length 1..255 "A unique string defined by you"; FirewallDomainList.StatusMessage -> StatusMessage @length 0..255.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Representative: replay fixture `route53resolver-auto-allowlist-rule-domain-views`, step `task#2` — CreateFirewallRule without FirewallDomainRedirectionAction; observe the member absent from the 200 body instead of defaulting to INSPECT_REDIRECTION_DOMAIN.
3. In the same fixture, steps `task#3` (ListFirewallRules), `task#8` (DeleteFirewallRule) and `task#6` (GetFirewallDomainList) show the same missing member and the CreatorRequestId substitution.
4. Replay `route53resolver-import-firewall-domains-operation-outside-replace-rejected#task#7`: ImportFirewallDomains followed by GetFirewallDomainList returns the generic update StatusMessage.
