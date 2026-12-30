Issue-Source: trace-sweep-divergence
Issue-Trace: esdef-create-domain-gp2-server-defaults
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: esdef-create-domain-gp2-server-defaults esdef-create-domain-gp3-server-defaults domain-upgrade-eligibility-check-history
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|UpgradeDomain|2xx->2xx|$.UpgradeId
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 996e06bdeeb5eff337d081d8de0a25baaf3742d8

# es domain-lifecycle responses carry emulator-chosen values: the default off-peak window hour and the UpgradeId form

> _Note: this issue was identified against the code base at commit `996e06bdeeb5eff337d081d8de0a25baaf3742d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Four net-new wire divergences on the `es` surface share ONE family of fault: values the SERVICE chooses for a domain-lifecycle response — the server-side default off-peak maintenance window start hour, and the identifier minted for a domain upgrade — are chosen by the emulator rather than produced the way the service produces them. The shapes and statuses are all correct. There are 4 causes to close.

Cause 1 of 4: the server-side default off-peak window start hour is 6 where AWS's is 5 (fixture esdef-create-domain-gp2-server-defaults, step task#2; the same cluster also covers esdef-create-domain-gp3-server-defaults#task#3 and #task#4).
AWS: Smithy CreateDomain -> POST /2021-01-01/opensearch/domain, 200; output DomainStatus.OffPeakWindowOptions: OffPeakWindowOptions {Enabled: Boolean, OffPeakWindow: OffPeakWindow {WindowStartTime: WindowStartTime {Hours: StartTimeHours @required @range 0..23 @default 0, Minutes: StartTimeMinutes @required @range 0..59 @default 0}}}. Hours is documented as "The start hour of the window in Coordinated Universal Time (UTC), using 24-hour time" and the window "will always be 10 hours, so you can't specify an end time". The model does not state the server-side default, so it is recorded behavior only: when a CreateDomain request supplies no OffPeakWindowOptions, the service enables the window and reports WindowStartTime Hours 5, Minutes 0 (UTC). The requirement is the value the service picks, not this one recording's literal: Minutes is 0 and Hours is the service's default start hour, which the corpus records as 5 for every such domain, independent of the EBS volume type (gp2 and gp3 fixtures agree).
Emulator: answers 200 with the right structure but reports DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6. Hypothesis: the default is computed from a fixed UTC offset for the local 10:00 P.M. the service documents (10 P.M. at UTC-8 = 06:00 UTC) instead of the offset the service actually applies (which yields 05:00 UTC), so the hour is one too high.
Why: the off-peak window is when the service is permitted to apply mandatory configuration changes and service-software updates. A client that reads the window back to schedule around it — or that asserts the default before overriding it — plans an hour that does not match the window the service will actually use, and a client comparing a configured window against the default sees a spurious difference.
Fix: the CreateDomain handler's server-side default for OffPeakWindowOptions (the operation's state/defaulting, where the domain record is built), not the serializer.
Traces: esdef-create-domain-gp2-server-defaults#task#2 (cluster also covers esdef-create-domain-gp3-server-defaults#task#3 and #task#4).

Cause 2 of 4: the same wrong default also leaks into the ModifyingProperties projection (fixture esdef-create-domain-gp3-server-defaults, step task#1).
AWS: as Cause 1; DomainStatus.ModifyingProperties carries one entry per property still being applied, whose PendingValue is the property's pending value serialized as a JSON string. For the off-peak window entry the recording's PendingValue is the string '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}}' — i.e. the same default as Cause 1, re-serialized.
Emulator: answers 200 and reports both DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6 and ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue = '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}'.
Why: a client that watches ModifyingProperties to learn what the service is about to apply is told it will apply a window one hour later than the one it will actually apply, so the two sources of truth in the same response disagree with AWS in the same direction and a client cannot detect the error by cross-checking them.
Fix: same default as Cause 1 — the ModifyingProperties entry must be serialized from the same defaulted value, so fixing the default fixes both fields.
Traces: esdef-create-domain-gp3-server-defaults#task#1.

Cause 3 of 4: the wrong default persists into the read-back (fixture esdef-create-domain-gp3-server-defaults, step task#2).
AWS: Smithy DescribeDomain -> GET /2021-01-01/opensearch/domain/{DomainName}, 200; output DomainStatus @required, carrying the same OffPeakWindowOptions the create response reported.
Emulator: answers 200 and reports DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6 where the recording reports 5 — the wrong default has been stored, not merely mis-serialized on the create path.
Why: the defect is durable: every later read of the domain, and anything derived from it, carries the wrong window.
Fix: same as Cause 1 — the value is wrong in stored domain state, so the fix belongs in the create-time defaulting rather than in the DescribeDomain handler.
Traces: esdef-create-domain-gp3-server-defaults#task#2.

Cause 4 of 4: UpgradeDomain mints an UpgradeId in a form the service does not issue (fixture domain-upgrade-eligibility-check-history, step task#4).
AWS: Smithy UpgradeDomain -> POST /2021-01-01/opensearch/upgradeDomain, 200; output UpgradeId targets String with no @length and no @pattern, so the id's form is recorded behavior only. The corpus does not assert the recorded id literally — it asserts its SHAPE (the expected value is reported as '<shaped-not-asserted>'), so this is not a per-run identifier difference: the emulator's value fails the shape the recorded identifier has.
Emulator: answers 200 and returns $.UpgradeId as a hyphenated lowercase RFC-4122 UUID ('8b6298ab-330e-4717-a80b-f8713d2bcd57'), which does not match the shape of the identifier the recording carries.
Why: UpgradeId is the handle a client correlates with the upgrade it just started (and with the entries GetUpgradeStatus/GetUpgradeHistory report). A client that stores it in a typed/constrained field, or that pattern-matches it to tell an upgrade id from another identifier, sees an id in a form the service never issues.
Fix: the UpgradeDomain handler's UpgradeId minting (the operation's handler/state), so the id is generated in the service's form rather than as a generic UUID.
Traces: domain-upgrade-eligibility-check-history#task#4.

Prior art, named for the fixer: the open issue 20261228T172127Z-es-engine-version-catalog-diverges-from-aws-a.md owns the es EngineVersion clusters in this same replay (it is reported as owned_by for the CreateDomain/DeleteDomain EngineVersion 'OpenSearch_3.9' divergences) and does not reach the off-peak-window default or the UpgradeId form; the replay reports owned_by EMPTY and stub_path empty for all four clusters filed here. The open issue 20261226T212828Z-opensearch-5-net-new-causes-a-created-domain.md concerns created resources never being reported settled on the `opensearch` token and does not cover these fields.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 19 divergence clusters, these four with stub_path empty and owned_by empty.

Cause 1 — fixture esdef-create-domain-gp2-server-defaults step task#2, CreateDomain, expected 200 / actual 200, affected_count 3 (also esdef-create-domain-gp3-server-defaults#task#3, #task#4):
  $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch — expected 5, got 6

Cause 2 — fixture esdef-create-domain-gp3-server-defaults step task#1, CreateDomain, expected 200 / actual 200:
  $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch — expected 5, got 6
  $.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue: value_mismatch — expected '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}}', got '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}'

Cause 3 — fixture esdef-create-domain-gp3-server-defaults step task#2, DescribeDomain, expected 200 / actual 200:
  $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch — expected 5, got 6

Cause 4 — fixture domain-upgrade-eligibility-check-history step task#4, UpgradeDomain, expected 200 / actual 200:
  $.UpgradeId: value_mismatch — expected '<shaped-not-asserted>' (the corpus grades this identifier on its shape, not on the recorded literal), got '8b6298ab-330e-4717-a80b-f8713d2bcd57', a hyphenated lowercase UUID

Model references used: CreateDomain output DomainStatus; OffPeakWindowOptions{Enabled, OffPeakWindow}; OffPeakWindow{WindowStartTime}; WindowStartTime{Hours @required @range 0..23 @default 0, Minutes @required @range 0..59 @default 0}; DescribeDomain -> GET /2021-01-01/opensearch/domain/{DomainName} with DomainStatus @required; UpgradeDomain -> POST /2021-01-01/opensearch/upgradeDomain with output UpgradeId: String (unconstrained).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1-2: replay fixtures esdef-create-domain-gp2-server-defaults step task#2 and esdef-create-domain-gp3-server-defaults step task#1 — POST /2021-01-01/opensearch/domain with the fixture's body, which supplies no OffPeakWindowOptions — and read DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime in the 200 response: Hours is 6 where the recording has 5, and on the gp3 step the ModifyingProperties entry named OffPeakWindowOptions carries the same 6 inside its serialized PendingValue.
3. Cause 3: replay esdef-create-domain-gp3-server-defaults step task#2 — GET /2021-01-01/opensearch/domain/{DomainName} for the domain just created — and read the same path: it still reports Hours 6, so the wrong default is stored.
4. Cause 4: replay fixture domain-upgrade-eligibility-check-history step task#4 — POST /2021-01-01/opensearch/upgradeDomain — and inspect $.UpgradeId in the 200 response: it is a hyphenated lowercase UUID, which fails the shape comparison against the recorded identifier (the corpus does not compare the literal id).
