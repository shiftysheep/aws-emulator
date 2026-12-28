Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-query-log-config-policy-arn-and-document-length-edges
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-query-log-config-policy-arn-and-document-length-edges route53resolver-update-resolver-config-autodefined-reverse-flag-outside-enum
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|CreateResolverQueryLogConfig|2xx->2xx|$.ResolverQueryLogConfig.Arn
Issue-Key: route53resolver|CreateResolverQueryLogConfig|2xx->2xx|$.ResolverQueryLogConfig.Id
Issue-Key: route53resolver|GetResolverConfig|2xx->2xx|$.ResolverConfig.Id
Issue-Key: route53resolver|UpdateResolverConfig|2xx->2xx|$.ResolverConfig.Id
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53resolver generates resource identifiers that do not match the AWS id shape

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResolverQueryLogConfig

## Description
SHARED FAULT: the identifiers the emulator mints for query-logging configurations and Resolver configurations do not have the shape AWS's ids have. These fixture steps assert the id by SHAPE rather than by literal value (the recording carries `<shaped-not-asserted>` for them, so a per-run id is explicitly not the requirement), and the emulator's generated value fails that shape. The malformed id then propagates into the resource ARN. THREE causes; all must be closed.

Cause 1 of 3 — CreateResolverQueryLogConfig mints a malformed ResolverQueryLogConfig.Id, and embeds it in the Arn.
AWS: Smithy says only that ResolverQueryLogConfig.Id targets `ResourceId` (@length 1..64) and Arn targets `Arn` (@length 1..255) — no pattern — so this is recorded behavior only: the recording requires the id to match the query-log-config id shape, namely the prefix `rqlc-` followed by a fixed-width lowercase-hex suffix, and the Arn to be `arn:<partition>:route53resolver:<region>:<account>:resolver-query-log-config/<that id>`.
Emulator: HTTP 200, but `$.ResolverQueryLogConfig.Id` is `rqlc-` followed by a SEVENTEEN-digit hex suffix, which fails the shape assertion, and `$.ResolverQueryLogConfig.Arn` embeds the same malformed id. Hypothesis: the id generator emits an odd-width hex suffix where AWS emits an even fixed width, so every id of this family is off by one digit.
Why: clients and IaC providers that pattern-match or length-check Resolver ids (and ARN parsers built on the same shape) reject or mis-parse every query-logging configuration the emulator creates, and the defect is inherited by every downstream reference to the ARN.
Fix: the id/ARN generation used by CreateResolverQueryLogConfig's state — the generated suffix must match the AWS id shape for this resource family; the Arn is derived from it and needs no separate change once the id is right.
Traces: route53resolver-query-log-config-policy-arn-and-document-length-edges#setup#2.

Cause 2 of 3 — GetResolverConfig returns a malformed ResolverConfig.Id.
AWS: Smithy: ResolverConfig.Id targets `ResourceId` (@length 1..64), no pattern — recorded behavior only: the id must match the Resolver-configuration id shape, prefix `rslvr-rc-` followed by a fixed-width lowercase-hex suffix.
Emulator: HTTP 200 with `$.ResolverConfig.Id` = `rslvr-rc-` followed by a seventeen-digit hex suffix, failing the shape assertion. Same generator as cause 1.
Why: as cause 1 — reads of the Resolver configuration hand the client an id no AWS-shaped parser accepts.
Fix: the id generation behind the ResolverConfig state/projection.
Traces: route53resolver-update-resolver-config-autodefined-reverse-flag-outside-enum#task#4 (cluster also covers #task#6).

Cause 3 of 3 — UpdateResolverConfig returns the same malformed ResolverConfig.Id.
AWS: as cause 2; the update response echoes the configuration with a correctly shaped Id.
Emulator: HTTP 200 with the same seventeen-digit-suffix `rslvr-rc-<hex>` value.
Why: as cause 2, on the write path, so a client that keys state on the id returned from the update stores a malformed id.
Fix: the shared ResolverConfig projection / id generation (same component as cause 2).
Traces: route53resolver-update-resolver-config-autodefined-reverse-flag-outside-enum#task#5.

Note on scope: this issue is about the SHAPE of the generated id, not about any particular run's value — the hex digits themselves differ per run and are not a requirement.

## Evidence
All three are HTTP 200 on both sides; the fixtures assert these members by shape (recorded expectation `<shaped-not-asserted>`) and the emulator's value fails the assertion.
- route53resolver-query-log-config-policy-arn-and-document-length-edges#setup#2 (CreateResolverQueryLogConfig): `$.ResolverQueryLogConfig.Id` actual 'rqlc-5910a2dec89025cc1' (prefix + 17 hex digits); `$.ResolverQueryLogConfig.Arn` actual 'arn:aws:route53resolver:<region>:<account>:resolver-query-log-config/rqlc-5910a2dec89025cc1', embedding the same suffix.
- route53resolver-update-resolver-config-autodefined-reverse-flag-outside-enum#task#4 (and #task#6, GetResolverConfig): `$.ResolverConfig.Id` actual 'rslvr-rc-b214bc6a057959d42' (prefix + 17 hex digits).
- route53resolver-update-resolver-config-autodefined-reverse-flag-outside-enum#task#5 (UpdateResolverConfig): `$.ResolverConfig.Id` actual 'rslvr-rc-b214bc6a057959d42'.
Smithy reference: ResolverQueryLogConfig.Id and ResolverConfig.Id both target ResourceId @length min 1 max 64 with no pattern trait, and ResolverQueryLogConfig.Arn targets Arn @length min 1 max 255 — the model constrains length only, so the shape requirement is the recorded one.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Representative: replay fixture `route53resolver-query-log-config-policy-arn-and-document-length-edges`, step `setup#2` — CreateResolverQueryLogConfig; inspect `ResolverQueryLogConfig.Id` and `.Arn` and count the hex digits after the `rqlc-` prefix.
3. Replay `route53resolver-update-resolver-config-autodefined-reverse-flag-outside-enum#task#4` (GetResolverConfig) and `#task#5` (UpdateResolverConfig) and inspect `ResolverConfig.Id` after the `rslvr-rc-` prefix.
4. Compare each against the id shape the recording asserts for that resource family.
