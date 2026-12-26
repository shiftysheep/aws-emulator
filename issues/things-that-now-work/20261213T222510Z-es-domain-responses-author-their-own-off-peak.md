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
Issue-Commit: eb7481b74192a146c918ab23be23890e6e0693d4

# es domain responses author their own off-peak window default and upgrade id

> _Note: this issue was identified against the code base at commit `eb7481b74192a146c918ab23be23890e6e0693d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
4 causes on the es (Amazon OpenSearch Service, endpoint prefix `es`) control plane. All four are values the emulator authors itself where AWS computes them, so a 200 response is structurally right and semantically wrong. Numbered causes follow; a fixer must close all four.

Cause 1 of 4 - CreateDomain serves the wrong default off-peak window start hour (fixture esdef-create-domain-gp2-server-defaults, step task#2; the same cluster also covers esdef-create-domain-gp3-server-defaults task#3 and task#4).
AWS: Smithy com.amazonaws.opensearch#OffPeakWindow.WindowStartTime -> WindowStartTime{Hours: long, required, @range 0..23, doc "The start hour of the window in Coordinated Universal Time (UTC), using 24-hour time"; Minutes: long, required, @range 0..59}. When CreateDomain is called without OffPeakWindowOptions, AWS enables the window and fills in a default start time; the recorded response (recorded behavior only - the model states no default value) carries DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime = {Hours: 5, Minutes: 0}. Hypothesis: the default start hour is the region's 10:00 P.M. local time rendered in UTC, so it is derived per region rather than being a single constant.
Emulator: answers 200 but with WindowStartTime.Hours = 6 (Minutes = 0 is correct).
Why: a client that reads back the window it never configured - to render a maintenance schedule, or to decide whether it needs to override it - is told the domain's mandatory-change window opens an hour later than it does, and any assertion against the service default fails.
Fix: the default OffPeakWindowOptions the CreateDomain handler installs on a domain created without that block, in the es/opensearch domain-create path, and the DomainStatus projection that serves it.

Cause 2 of 4 - the same wrong default is echoed into ModifyingProperties (fixture esdef-create-domain-gp3-server-defaults, step task#1).
AWS: the pending value AWS publishes for the OffPeakWindowOptions property on a freshly created domain is the JSON document {"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}} - the same default as Cause 1, serialized into DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue (recorded behavior only).
Emulator: publishes {"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}, and the live OffPeakWindowOptions member on the same response again reports Hours 6.
Why: the pending-value document is what a client diffs to learn what the service is about to apply, so it propagates the wrong hour into change-tracking as well as into the live config.
Fix: as Cause 1 - the serializer that renders the off-peak pending value reads the same defaulted state, so one default fixes both, but both members must be re-checked.

Cause 3 of 4 - DescribeDomain repeats the wrong default on read (fixture esdef-create-domain-gp3-server-defaults, step task#2).
AWS: DescribeDomain returns the stored off-peak window; for a domain created without OffPeakWindowOptions that is WindowStartTime {Hours: 5, Minutes: 0} (recorded behavior only).
Emulator: 200 with DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6.
Why: the read path is where most clients observe the window, so the wrong default is durable and not merely a create-time artifact.
Fix: the DescribeDomain DomainStatus projection reads the same stored default; it needs no separate rule, only re-verification after Cause 1 is corrected.

Cause 4 of 4 - UpgradeDomain mints an UpgradeId of the wrong form (fixture domain-upgrade-eligibility-check-history, step task#4).
AWS: Smithy com.amazonaws.opensearch#UpgradeDomainResponse.UpgradeId targets String with no pattern, so the model constrains nothing; recorded behavior only - the recorded UpgradeId does not have the random-UUIDv4 shape, and the replay's shape assertion on that member fails against the emulator's value.
Emulator: answers 200 with UpgradeId set to a freshly generated UUIDv4 (the run under review produced 7bd23a62-cc75-4b74-9919-ae58c6e3f1eb; that literal is one run's value, not the requirement - the requirement is the form).
Why: a client that stores the UpgradeId and later correlates it with the domain's upgrade/change history gets an identifier in a shape AWS never issues, so any client-side validation or parsing of the identifier's form rejects it.
Fix: the UpgradeId minted in the UpgradeDomain handler (identifier generation for the domain-upgrade path), not the response serializer.

Related open issues: none of these four is claimed by an open issue - the replay reports owned_by empty for all four clusters. The off-peak default is distinct from the es refusal-wording issues (20261209T121148Z-es-refusals-answer-the-wrong-status-and-error.md) and from the write-response value issue 20261212T031317Z-es-domain-and-package-write-responses-report-values.md, which carry their own replay keys for other steps.

## Evidence
Cause 1 (esdef-create-domain-gp2-server-defaults#task#2, CreateDomain, 200 vs 200): $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 5, got 6. Cluster affected_count 3 (also esdef-create-domain-gp3-server-defaults task#3, task#4).
Cause 2 (esdef-create-domain-gp3-server-defaults#task#1, CreateDomain, 200 vs 200): $.DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue expected '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":5,"Minutes":0}}}', got '{"Enabled":true,"OffPeakWindow":{"WindowStartTime":{"Hours":6,"Minutes":0}}}'; $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 5, got 6.
Cause 3 (esdef-create-domain-gp3-server-defaults#task#2, DescribeDomain, 200 vs 200): $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 5, got 6.
Cause 4 (domain-upgrade-eligibility-check-history#task#4, UpgradeDomain, 200 vs 200): $.UpgradeId failed its shape assertion - the emulator served a UUIDv4 where the recorded response carries an identifier of a different form.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture esdef-create-domain-gp2-server-defaults step task#1..task#2 - CreateDomain for a gp2 domain with no OffPeakWindowOptions in the request; read DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours in the 200 response.
3. Cause 2/3: replay fixture esdef-create-domain-gp3-server-defaults steps task#1 and task#2 - same create without OffPeakWindowOptions, then DescribeDomain on the new domain; read the same member and DomainStatus.ModifyingProperties[Name="OffPeakWindowOptions"].PendingValue.
4. Cause 4: replay fixture domain-upgrade-eligibility-check-history step task#4 - UpgradeDomain on the created domain; inspect UpgradeId in the 200 response.
