Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: es.autotune-maintenance-schedules-limit-101-rejected-100-stored
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es.autotune-maintenance-schedules-limit-101-rejected-100-stored|_wait_settled#15|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: d9015e5ed28d54d74ffee430ba4f9065c5b3eb85

# es domain status reports Created=true while the domain is still provisioning (Processing=true / DomainProcessingStatus=Creating)

> _Note: this issue was identified against the code base at commit `d9015e5ed28d54d74ffee430ba4f9065c5b3eb85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeElasticsearchDomain

## Description
Cause 1 of 1: ElasticsearchDomainStatus$Created is emitted as true from the instant CreateElasticsearchDomain returns, so a domain that is still being created is reported as created. Failing check: es.autotune-maintenance-schedules-limit-101-rejected-100-stored.

AWS: ElasticsearchDomainStatus$Created is the domain CREATION status, not a "a record exists" flag. Smithy (com.amazonaws.elasticsearchservice#ElasticsearchDomainStatus, member Created, type Boolean): "The domain creation status. True if the creation of an Elasticsearch domain is complete. False if domain creation is still in progress." The sibling member Processing is the CONFIGURATION status: "True if Amazon Elasticsearch Service is processing configuration changes. False if the configuration is active." The two are therefore not independent during the initial create: while a domain is being created for the first time, AWS reports Created=false together with Processing=true (and DomainProcessingStatus="Creating"), and only once creation completes does Created flip to true and Processing to false. There is no AWS state in which a first-time create is simultaneously "creation complete" (Created=true) and "Creating".

Emulator: CreateElasticsearchDomain stores created=true at insert time and every read echoes that stored constant, so Created is true for the whole provisioning span. The replay of the check above observed exactly that pair on the first DescribeElasticsearchDomain issued after a successful create: "Processing=True Created=True". The emulator even contradicts itself in the same response body, because it DOES model the creating phase on its other two members: while the provisioning deadline has not fallen due and the domain is still at its first config version it reports Processing=true and DomainProcessingStatus="Creating", i.e. a body that says both "creation is complete" and "Creating" at once. Status code and error code do not diverge here (200, no error) — only the Created member of the body.

Why: Created is the member a client polls to learn that a brand-new domain exists and is usable; that is precisely the signal the failing check waits on (Processing=false AND Created=true). Because the emulator never emits Created=false, a client that waits on Created alone — the common waiter shape for this API, and what the AWS console/CLI readiness checks key on — concludes a domain is finished creating at the moment the create call returns, then issues index/search or configuration calls against a domain real AWS would still be building. Conversely a test that asserts it observes the documented "creation still in progress" state (Created=false) can never observe it against the emulator, so the in-progress branch of the client's own code is never exercised.

Fix: the es service state that computes the domain status — crate::state::Domain (the stored `created` flag set at create) and Domain::domain_status, which copies it straight onto the response. Created must be DERIVED from the same provisioning clock that already drives Processing and DomainProcessingStatus for the first config version: false while the initial create is still provisioning (the window in which processing_status() returns "Creating"), true once that deadline has passed, and it must not be reset to false by later configuration updates (only the initial create is a creation). CreateElasticsearchDomain's own echoed DomainStatus, which is built from the same record, picks this up with no further change.

Traces: failing check es.autotune-maintenance-schedules-limit-101-rejected-100-stored (service es), whose first post-create describe reported Processing=True Created=True. Code: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/state.rs line 856 (`created: true` in Domain::create), line 942 (`created: Some(self.created)` in Domain::domain_status), lines 906-917 (processing_status(), which reports "Creating" over the same window) and line 947 (`processing: Some(self.processing(now))`); services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/ops/create_elasticsearch_domain.rs lines 441-445 (the create echoes the same computed status).

## Evidence
Behavioral check es.autotune-maintenance-schedules-limit-101-rejected-100-stored (service es), verdict mismatch:

  File "check_es_autotune_maintenance_schedules_limit_101_rejected_100_stored.py", line 116, in run
    _wait_settled(ctx, es, ok_name)
  File "check_es_autotune_maintenance_schedules_limit_101_rejected_100_stored.py", line 81, in _wait_settled
    raise AssertionError(
  AssertionError: domain still processing after -60s: Processing=True Created=True

The check creates a domain with 100 Auto-Tune maintenance schedules (that create and its 101-schedule refusal both behaved as recorded) and then polls DescribeElasticsearchDomain for the settled state Processing=false AND Created=true. The observed pair on the poll was Processing=True, Created=True.

Expected (AWS, per the model's own wording): during the initial create the pair is Processing=true / Created=FALSE (DomainProcessingStatus "Creating"), and after creation completes Processing=false / Created=true. Created=true never co-occurs with a first-time create still in progress.

Actual (emulator): Created=true is reported together with Processing=true. Source of the constant: services/.../src/state.rs Domain::create sets `created: true` at insert (line 856) and Domain::domain_status forwards it verbatim (line 942), while the neighbouring members on the very same response are computed from the provisioning deadline (line 947 `processing`, lines 906-917 `processing_status` returning "Creating" at config_version 1). So the body is internally inconsistent: DomainProcessingStatus="Creating" alongside Created=true.

Not part of this finding, and stated so the fixer is not misled: the AssertionError's "-60s" is the check's own remaining-time budget at that point (min(1700, time_left-120) went negative), so the poll loop gave up after a single sample instead of re-polling. That budget figure is a per-run harness value and is NOT the defect; the defect is the Created/Processing pair the single sample captured, which is wrong no matter how long the check waits, because the emulator emits Created=true for the entire provisioning window.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Call CreateElasticsearchDomain (service es) with a fresh name, e.g. ElasticsearchVersion 7.10, ElasticsearchClusterConfig {InstanceType: t3.small.elasticsearch, InstanceCount: 1}, EBSOptions {EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}.
3. Immediately (within the emulator's provisioning window, before the domain settles) call DescribeElasticsearchDomain with that DomainName and read DomainStatus.
4. Observe DomainStatus.Processing == true and DomainStatus.DomainProcessingStatus == "Creating" — the domain is still being created — while DomainStatus.Created == true. AWS reports Created == false for exactly that window and flips it to true only when creation completes.
5. Poll again after the emulator's provisioning span: Processing becomes false, but Created was already true throughout, so no client can ever observe the documented "creation still in progress" value.
