Issue-Source: trace-sweep-divergence
Issue-Trace: domain-upgrade-eligibility-check-history
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: domain-upgrade-eligibility-check-history esdef-create-domain-gp2-server-defaults esdef-create-domain-gp3-server-defaults
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|UpgradeDomain|2xx->2xx|$.UpgradeId
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 60c8cd6642045e0f9f2d2a651f7f26dd5df60daa

# es: UpgradeDomain UpgradeId form and the server-assigned default off-peak window start hour diverge

> _Note: this issue was identified against the code base at commit `60c8cd6642045e0f9f2d2a651f7f26dd5df60daa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpgradeDomain

## Description
Four wire clusters on the OpenSearch Service domain API (wire service token `es`, the API whose operations are CreateDomain/DescribeDomain/UpgradeDomain under /2021-01-01) diverge on values the SERVER assigns. All four answer the modelled status (200) and differ only in assigned response values. Causes 2-4 share one root (the default off-peak window start hour) but are three distinct replay clusters, so all three must be re-replayed before this issue is closed.

Cause 1 of 4: UpgradeDomain mints UpgradeId in the wrong form.
AWS: recorded behavior only - Smithy: UpgradeDomain output member `UpgradeId` targets the unconstrained `String` shape (no @pattern, no @length), so the model states nothing about its form; the recording is what fixes it. The fixture asserts UpgradeId by SHAPE (expected value is reported as '<shaped-not-asserted>'), i.e. the recorded OpenSearch-issued upgrade identifier has a form the assertion encodes, and a bare RFC-4122 UUID is not it.
Emulator: returns a bare lower-case UUIDv4 as UpgradeId (the replayed run produced 'e31560e3-e4db-47af-9669-a10d7547c186'; the literal value is per-run, the UUID FORM is the defect).
Why: a client that keys an upgrade by UpgradeId, or validates/round-trips it against the shape AWS issues, accepts an identifier AWS never mints; anything that parses the id to recover its service-assigned structure breaks against the emulator while passing against AWS.
Fix: the UpgradeDomain handler's identifier minting (the id is assigned where the upgrade record is created in the domain state), not its serializer.
Traces: domain-upgrade-eligibility-check-history#task#4 (UpgradeDomain, 200 -> 200, $.UpgradeId).

Cause 2 of 4: CreateDomain's server-assigned default off-peak window starts an hour late.
AWS: Smithy: OffPeakWindowOptions{Enabled, OffPeakWindow}; OffPeakWindow.WindowStartTime -> WindowStartTime{Hours @range 0..23 required default 0, Minutes @range 0..59 required default 0}, documented as 'The start hour of the window in Coordinated Universal Time (UTC), using 24-hour time' for a 'custom 10-hour, low-traffic window'. The model does not state the default, so the server default is recorded behavior only: a CreateDomain request that supplies no OffPeakWindowOptions is answered with DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime = {Hours: 5, Minutes: 0}. That is the service's assigned default, not a per-run value.
Emulator: answers DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6 (Minutes 0 is correct), on both the gp2 and gp3 server-default creates.
Why: a client that reads back the window the service assigned - to schedule around it, to assert its own maintenance plan, or to diff it before an UpdateDomainConfig - is told the domain's mandatory-change window opens at 06:00 UTC when AWS opened it at 05:00 UTC, so every derived window boundary (and the 10-hour span computed from it) is off by an hour.
Fix: the CreateDomain handler's defaulting of OffPeakWindowOptions in domain state (the constant that seeds WindowStartTime.Hours), not the serializer.
Traces: esdef-create-domain-gp2-server-defaults#task#2 (CreateDomain, 200 -> 200), whose cluster also covers esdef-create-domain-gp3-server-defaults#task#3 and #task#4.

Cause 3 of 4: the same wrong hour is published in CreateDomain's ModifyingProperties pending value.
AWS: recorded behavior only - on the create that stages the off-peak window, DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue is the JSON document of the window being applied, and it carries the same server default as the effective options: {"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}}.
Emulator: publishes {"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}} and, in the same response, OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6.
Why: a client that watches ModifyingProperties to learn what the service is about to apply is shown a window it will never get, and the pending value disagrees with what AWS would settle on.
Fix: the same defaulting in CreateDomain's domain state - PendingValue is rendered from it, so it must not be seeded independently.
Traces: esdef-create-domain-gp3-server-defaults#task#1 (CreateDomain, 200 -> 200, $.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue and $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours).

Cause 4 of 4: DescribeDomain echoes the wrong default hour back.
AWS: recorded behavior only - DescribeDomain on a domain created with no OffPeakWindowOptions reports the window the service assigned, WindowStartTime {Hours: 5, Minutes: 0}.
Emulator: reports Hours = 6, i.e. the wrong default is persisted, not just mis-rendered on the create response.
Why: the divergence survives the create, so a client that (correctly) re-reads the domain rather than trusting the create response still gets the wrong maintenance window.
Fix: once the CreateDomain default is corrected in domain state, DescribeDomain's projection needs no separate change - but this cluster must be re-replayed to confirm the stored value, not only the create response, is right.
Traces: esdef-create-domain-gp3-server-defaults#task#2 (DescribeDomain, 200 -> 200, $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours).

No open issue owns any of these four clusters (the replay reports owned_by empty and stub_path empty for all four). The open issue 20261231T161212Z-es-a-freshly-created-domain-is-never-reported.md concerns domain settling (Processing), not assigned window/id values, and does not cover them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, bootstrap_signal false, 811 steps, 689 passed).

1) domain-upgrade-eligibility-check-history#task#4 - UpgradeDomain, expected 200, actual 200:
   $.UpgradeId: value_mismatch (expected '<shaped-not-asserted>', got 'e31560e3-e4db-47af-9669-a10d7547c186')

2) esdef-create-domain-gp2-server-defaults#task#2 - CreateDomain, expected 200, actual 200 (cluster of 3: also esdef-create-domain-gp3-server-defaults#task#3, #task#4):
   $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 5, got 6)

3) esdef-create-domain-gp3-server-defaults#task#1 - CreateDomain, expected 200, actual 200:
   $.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue: value_mismatch (expected '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}}', got '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}')
   $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 5, got 6)

4) esdef-create-domain-gp3-server-defaults#task#2 - DescribeDomain, expected 200, actual 200:
   $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 5, got 6)

Model grounding (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json): UpgradeDomain output UpgradeId -> String (unconstrained); WindowStartTime.Hours -> StartTimeHours, required, @range min 0 max 23, doc 'The start hour of the window in Coordinated Universal Time (UTC), using 24-hour time'; OffPeakWindow doc 'A custom 10-hour, low-traffic window during which OpenSearch Service can perform mandatory configuration changes on the domain'.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture domain-upgrade-eligibility-check-history, step task#4 - POST /2021-01-01/opensearch/upgradeDomain with PerformCheckOnly semantics as recorded, and compare $.UpgradeId against the recorded shape: the emulator answers a bare UUIDv4.
4. Causes 2-4: replay fixtures esdef-create-domain-gp2-server-defaults (task#2) and esdef-create-domain-gp3-server-defaults (task#1, task#2, task#3, task#4) - CreateDomain with no OffPeakWindowOptions in the request, then DescribeDomain on the created domain, and read DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours plus DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue: the emulator reports hour 6 where the recording has hour 5.
