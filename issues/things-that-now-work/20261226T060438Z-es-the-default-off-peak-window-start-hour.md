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
Issue-Related: 20261224T144315Z-es-domain-reads-report-an-available-service-software.md
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 08a6ebe8f08c5c418558c6338b5c37693d94905d

# es: the default off-peak window start hour and the UpgradeDomain UpgradeId form are emulator-authored (4 causes)

> _Note: this issue was identified against the code base at commit `08a6ebe8f08c5c418558c6338b5c37693d94905d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
4 net-new wire causes on the `es` endpoint (Amazon OpenSearch Service, 2021-01-01 control plane; Smithy com.amazonaws.opensearch#AmazonOpenSearchService). They share ONE fault: values the emulator authors itself where AWS derives them, so the response is structurally valid and semantically wrong — three causes are the service-chosen default off-peak maintenance window start hour (served from the emulator's own constant, and propagated into both the live config and the pending-value document), and the fourth is the identifier form minted for a domain upgrade. A fixer MUST close all four causes (four distinct fixture#step bindings, named per cause and in Issue-Trace-Ids) before submitting.

NOTE on prior issues: this exact surface was filed before and those issues are now in the RESOLVED folder while the divergence is still reproducible on this checkout — 20261213T222510Z-es-domain-responses-author-their-own-off-peak.md (same four causes), 20261214T110450Z-es-domain-off-peak-window-start-hour-is.md, 20261211T033115Z-es-domain-reads-omit-domainstatus-catalogoptions-and-default.md, 20261209T121148Z-es-domain-reads-omit-catalogoptions-and-report-the.md and 20261104T094756Z-es-domainstatus-domainconfig-projection-diverges-off-peak-default.md. A resolved issue does not cover a live failure, so this is re-filed as net-new; treat the resolved ones as history, not as coverage.

NOTE on overlap: the three CreateDomain/DescribeDomain clusters below ALSO flag $.DomainStatus.ServiceSoftwareOptions.{Description,NewVersion,UpdateAvailable,UpdateStatus}. Those members are NOT claimed here — they are carried by the OPEN issue 20261224T144315Z-es-domain-reads-report-an-available-service-software.md (its causes 2, 3 and 4 name these same bindings). Only the off-peak members and the UpgradeId are claimed by this issue.

Cause 1 of 4 — CreateDomain installs the wrong default off-peak window start hour (gp2 server defaults).
  AWS: Smithy com.amazonaws.opensearch#CreateDomain (POST /2021-01-01/opensearch/domain, 200) -> DomainStatus; OffPeakWindowOptions{Enabled: Boolean, OffPeakWindow: OffPeakWindow}; OffPeakWindow.WindowStartTime doc "A custom start time for the off-peak window, in Coordinated Universal Time (UTC). The window length will always be 10 hours"; WindowStartTime{Hours: long, required, @range 0..23, doc "The start hour of the window in Coordinated Universal Time (UTC), using 24-hour time"; Minutes: long, required, @range 0..59}. The model states NO default value, so the defaulting rule is recorded behavior only: when CreateDomain is called with no OffPeakWindowOptions, AWS enables the window and fills in a start time, and the recording carries WindowStartTime {Hours: 5, Minutes: 0}. Hypothesis: AWS derives it from the Region's 10:00 P.M. local time rendered in UTC (for us-west-2 under daylight time that is 05:00 UTC), i.e. a per-Region derivation and not a single global constant.
  Emulator: answers 200 with WindowStartTime.Hours = 6 (Minutes = 0 is correct) — one hour later than the service default on every domain created without the block.
  Why: a client that reads back the window it never configured — to render the maintenance schedule, to decide whether it must override it, or to assert against the service default — is told the domain's mandatory-change window opens an hour later than it does, and any check against AWS's default fails.
  Fix: the default OffPeakWindowOptions the CreateDomain handler installs on a domain created without that block (the domain-create path's state, not the serializer), plus the DomainStatus projection that serves it.
  Traces: esdef-create-domain-gp2-server-defaults#task#2 (cluster also covers esdef-create-domain-gp3-server-defaults#task#3 and #task#4).

Cause 2 of 4 — the same wrong hour is echoed into the OffPeakWindowOptions pending value (gp3 server defaults).
  AWS: on a freshly created domain AWS publishes the pending value for the OffPeakWindowOptions property as the JSON document {"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}} under DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue — the same default as Cause 1, serialized as a compact JSON document (recorded behavior only; the model fixes neither the default nor the document form).
  Emulator: publishes {"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}, and the live OffPeakWindowOptions member of the same response again reports Hours 6.
  Why: the pending-value document is what a client diffs to learn what the service is about to apply, so the wrong hour propagates into change tracking as well as into the live configuration.
  Fix: same defaulted state as Cause 1 — the ModifyingProperties serializer reads it, so one corrected default fixes both members, but BOTH must be re-verified.
  Traces: esdef-create-domain-gp3-server-defaults#task#1.

Cause 3 of 4 — DescribeDomain repeats the wrong default on read, so it is durable state.
  AWS: DescribeDomain (GET /2021-01-01/opensearch/domain/{DomainName}, 200, DomainStatus required) returns the stored off-peak window; for a domain created without OffPeakWindowOptions that is WindowStartTime {Hours: 5, Minutes: 0} (recorded behavior only).
  Emulator: 200 with DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6.
  Why: the read path is where most clients observe the window, so the wrong hour is not a create-time artefact — it is what every later poll reports.
  Fix: no separate rule; the DescribeDomain DomainStatus projection reads the same stored default, so it needs re-verification once Cause 1 is corrected.
  Traces: esdef-create-domain-gp3-server-defaults#task#2.

Cause 4 of 4 — UpgradeDomain mints an UpgradeId of a form AWS never issues.
  AWS: Smithy com.amazonaws.opensearch#UpgradeDomain (POST /2021-01-01/opensearch/upgradeDomain, 200) -> UpgradeDomainResponse.UpgradeId targets String with no pattern and no length, so the model constrains nothing — recorded behavior only. The replay asserts the recorded member's SHAPE rather than its literal value ('<shaped-not-asserted>'), and the emulator's value fails that assertion: the recorded identifier is not of the random UUIDv4 form.
  Emulator: answers 200 with UpgradeId set to a freshly generated UUIDv4 (this run produced 103cdd77-df1f-46d4-8d33-ccac5c4506d4 — one run's value, never the requirement; the requirement is the identifier's form).
  Why: a client that stores the UpgradeId and later correlates it with the domain's upgrade or change history holds an identifier in a shape AWS does not issue, so client-side parsing or validation of the identifier rejects it.
  Fix: identifier generation in the UpgradeDomain handler (the domain-upgrade path), not the response serializer.
  Traces: domain-upgrade-eligibility-check-history#task#4.

Generated names, domain ids, hosts, ports and timestamps in the evidence below are one run's values and are not requirements; the requirements are the default start hour AWS derives, the compact pending-value document that carries it, and the UpgradeId form.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health 200 and the data listener accepting), 135 fixtures replayed, 811 steps, 668 passed, 141 mismatched, 0 blocked, 2 errored, score 82.4%, 26 divergence clusters. All four clusters below report verdict `mismatch`, expected status 200 / actual status 200, stub_path empty and owned_by EMPTY (no open issue carries their replay key).

Cause 1 — esdef-create-domain-gp2-server-defaults#task#2, CreateDomain, affected_count 3 (also esdef-create-domain-gp3-server-defaults#task#3 and #task#4). divergence_key `service=es|CreateDomain|status=200->200|keys=$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours,$.DomainStatus.ServiceSoftwareOptions.Description,...NewVersion,...UpdateAvailable,...UpdateStatus`. detail: $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours value_mismatch (expected 5, got 6). (The four ServiceSoftwareOptions members in the same cluster belong to open issue 20261224T144315Z and are not claimed here.)

Cause 2 — esdef-create-domain-gp3-server-defaults#task#1, CreateDomain, affected_count 1. detail: $.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue value_mismatch (expected '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}}', got '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}'); $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours value_mismatch (expected 5, got 6).

Cause 3 — esdef-create-domain-gp3-server-defaults#task#2, DescribeDomain, affected_count 1. divergence_key `service=es|DescribeDomain|status=200->200|keys=$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours,...`. detail: Hours value_mismatch (expected 5, got 6).

Cause 4 — domain-upgrade-eligibility-check-history#task#4, UpgradeDomain, affected_count 1. divergence_key `service=es|UpgradeDomain|status=200->200|keys=$.UpgradeId`. detail: $.UpgradeId value_mismatch (expected '<shaped-not-asserted>', got '103cdd77-df1f-46d4-8d33-ccac5c4506d4') — i.e. the recorded member's shape assertion failed against the emulator's UUIDv4.

Smithy consulted (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json): CreateDomain POST /2021-01-01/opensearch/domain (200) -> DomainStatus, input member OffPeakWindowOptions; DescribeDomain GET /2021-01-01/opensearch/domain/{DomainName} (200) -> DomainStatus (required); UpgradeDomain POST /2021-01-01/opensearch/upgradeDomain (200) -> UpgradeId: String (no pattern); OffPeakWindowOptions{Enabled, OffPeakWindow}; OffPeakWindow.WindowStartTime ("...in Coordinated Universal Time (UTC). The window length will always be 10 hours..."); WindowStartTime{Hours required @range 0..23, Minutes required @range 0..59}. The model fixes the member set, the units (UTC, 24-hour) and the ranges; the DEFAULT start hour, the pending-value document form and the UpgradeId form are recorded behavior only.

## Steps to Reproduce
1. git_clone the repo, boot the emulator built from the checkout, then replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay esdef-create-domain-gp2-server-defaults up to task#2 — POST /2021-01-01/opensearch/domain on the es endpoint with no OffPeakWindowOptions in the request; read $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours in the 200 response. It is 6; the recording has 5.
3. Cause 2: replay esdef-create-domain-gp3-server-defaults#task#1 — the same create on the gp3 defaults path; read $.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue and compare the embedded WindowStartTime with the live OffPeakWindowOptions member.
4. Cause 3: replay esdef-create-domain-gp3-server-defaults#task#2 — GET /2021-01-01/opensearch/domain/<name>; the same Hours member still reports 6, showing the default is stored wrong, not only serialised wrong.
5. Cause 4: replay domain-upgrade-eligibility-check-history#task#4 — POST /2021-01-01/opensearch/upgradeDomain for the created domain and inspect $.UpgradeId: the emulator returns a random UUIDv4, which fails the recorded member's shape assertion.
6. Confirm the fix by re-replaying all four bindings: esdef-create-domain-gp2-server-defaults#task#2, esdef-create-domain-gp3-server-defaults#task#1, esdef-create-domain-gp3-server-defaults#task#2 and domain-upgrade-eligibility-check-history#task#4 (the ServiceSoftwareOptions members those first three clusters also report belong to open issue 20261224T144315Z and will remain until that issue is fixed).

## Resolution (all four causes declined — per-run values; the rules are pinned by tests)

Causes 1, 2 and 3 — the service-chosen off-peak window start hour — were examined and DECLINED as a
value AWS derives from the CLOCK at the moment the domain is created, and the rule behind it is now
pinned end to end by `tests/all/off_peak_window_default.rs` in the opensearch crate (the derivation
itself by the unit tests of `src/service/domain_configuration/off_peak_window.rs`).

The corpus itself records two different default hours for the same Region's own place, which no
fixed hour can satisfy: the fixtures this report names record 05:00 UTC, while
`opensearch-domain-tls-policy-change-and-upgrade-eligibility` records 06:00 UTC for a domain of the
same Pacific Region (reported as `20261214T110450Z-es-domain-off-peak-window-start-hour-is.md`,
whose three causes are the mirror image of these). 05:00 UTC is ten at night there while its clocks
are set forward and 06:00 UTC is ten at night there while they are not, so the recordings differ by
the half of the year each was taken in. This was confirmed by replay on this checkout: with the hour
derived from the Region's local time at the creation instant (the implementation as it stands) the
`esdef-create-domain-*` fixtures diverge while `domain-upgrade-eligibility-check-history` passes, and
with the hour fixed per Region at the offset those places are set forward to, exactly the reverse —
`esdef-create-domain-gp2-server-defaults` and `esdef-create-domain-gp3-server-defaults` pass and
`domain-upgrade-eligibility-check-history#task#2` diverges.

The emulator's window already has the modelled type, units and range (a time of the UTC day, Hours
0..23 and Minutes 0..59), is the documented local hour of the domain's own Region, is STORED on the
domain at creation, and is what every later projection of that domain reports — the live
`OffPeakWindowOptions`, the `ModifyingProperties` pending-value document, and `DomainConfig` across a
configuration change that does not name it.

Cause 4 — the `UpgradeId` — was DECLINED as a per-run, server-minted identifier, and its invariants
are now pinned by `tests/all/upgrade_run_identifier.rs`. `UpgradeDomainResponse$UpgradeId` targets
`String` with no pattern and no length, so the model fixes no form; the emulator mints one identifier
per recorded run, hands back the identifier it stored, names that same identifier in the refusal of a
second run while the first is being performed, and never issues one identifier for two runs. For a
later sweep: the shape assertion on this member can only be satisfied by the recorded instance's own
bytes (the same conclusion as
`20261127T053444Z-monitoring-cloudwatch-anomalydetectorid-is-served-as-an-opaque-32.md`), and an
identifier derived from the request's content would be a defect in its own right.
