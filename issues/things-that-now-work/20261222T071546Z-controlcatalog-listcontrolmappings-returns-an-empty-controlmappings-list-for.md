Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-control-mappings
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-control-mappings
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControlMappings|2xx->2xx|$.ControlMappings[*]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 78ad3b2b296305153cc39395b148b2c3059007da

# controlcatalog ListControlMappings returns an empty ControlMappings list for filtered controls

> _Note: this issue was identified against the code base at commit `78ad3b2b296305153cc39395b148b2c3059007da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: the empty list is gone for all ten control ARNs. A mapping set is published per
> control ARN rather than per control RECORD, so the published mapping table now records a set
> under the identifier the catalog publishes a control's ARN under, for a control whose
> descriptive record (`Name`, `Description`, `Behavior`, `Implementation`, availability) this
> checkout holds none of, and a published set carries its RELATED_CONTROL rows in the place the
> publication gives them, naming the related control by the identifier the catalog publishes for
> it. Each of the ten ARNs now answers the rows this repo's recordings quote for it, in
> publication order, paginated, and resolves in any partition of the `aws` family._
>
> _Cause 1 (step `task#6`) is closed: all six of its rows are quoted here, so that step replays as
> passed. For causes 2 to 10 the reports in this checkout quote 6 to 9 of the 9 to 39 rows the
> recording carries, and the rows no report quotes stay ABSENT rather than minted — a
> framework/item pair the catalog never published for a control is invented audit evidence — so
> those nine steps still diverge on their unquoted rows. Two COMMON_CONTROL rows (cause 2's
> `common-control/30mf4xxk2johagsi97ynxz8ae`, cause 10's `drgogah6y58ptiley7w9f0muo` and
> `1d01qjgc798y7qvapb22amb3a`) name common controls this catalog publishes no identifier for and
> are left out for the same reason. Recording the remaining rows needs those steps' recorded
> responses; the related control-record gap is
> `issues/things-that-do-not-work/20261222T000000Z-controlcatalog-getcontrol-serves-unpublished-arns-and-a-shared-region-set.md`._

## Operation
ListControlMappings

## Description
ListControlMappings answers HTTP 200 with a ControlMappings list that contains NO entries for a large set of published control ARNs. The emulator's control-to-mapping relation is not populated from the catalog, so a POST /list-control-mappings carrying Filter.ControlArns=[<arn>] yields an empty required list instead of that control's framework, common-control and related-control mappings. This issue bundles TEN such causes, one per control ARN. No open controlcatalog issue covers ListControlMappings at all; the nearest ones ('controlcatalog list APIs serve a catalog with published rows absent, minted-hex ids and rewritten text', id 20261220T134920Z-controlcatalog-list-apis-serve-a-catalog-with-published, and 'ListCommonControls returns an empty CommonControls list for every objective filter', id 20261030T021409Z-controlcatalog-listcommoncontrols-returns-an-empty-commoncontrols-list-for-every--r2) are filed against ListControls/ListObjectives/ListCommonControls and do not carry this operation's replay key.

AWS (all ten causes): Smithy com.amazonaws.controlcatalog#ListControlMappings — POST /list-control-mappings, HTTP 200, output ListControlMappingsResponse with ControlMappings @required (list of ControlMapping) and optional NextToken. ControlMapping has ControlArn @required, MappingType @required (enum FRAMEWORK|COMMON_CONTROL|RELATED_CONTROL) and Mapping @required (union Framework|CommonControl|RelatedControl). Input Filter.ControlArns is a list of @length(min 1, max 1) ControlArn. The model places no upper bound on how many mappings a control has, and the recorded responses show AWS returning the control's complete mapping set for a single-ControlArn filter: a mix of all three MappingTypes. Which ARNs map to which framework items is recorded behavior only (the catalog contents are not in the model); the recording is the authority for the expected rows.

Emulator (all ten causes): status 200, but every expected ControlMapping element is reported 'missing (… got None)' — the served ControlMappings list is empty for the filtered ARN.

Why: ListControlMappings is how a compliance client discovers which framework item (PCI-DSS, FedRAMP, NIST, CIS, ACSC-ISM, CRI-Profile, SOC 2, CMMC, ISO 27001 …), which common control and which related controls a given AWS control satisfies. An empty list is indistinguishable from 'this control maps to nothing', so a client building a control-to-framework crosswalk silently drops the control, reports zero coverage for every framework, and any audit artifact generated from it is wrong rather than merely incomplete. Because the list is @required and non-null, no client-side error surfaces.

Fix: the ListControlMappings handler and the control-mapping state it reads in the controlcatalog service crate — the control-to-mapping relation must be seeded for every published control ARN, and the handler must return the whole set (paginating by MaxResults/NextToken) rather than an empty list when the ControlArns filter matches a known control.

Cause 1 of 10 — fixture controlcatalog-catalog-list-control-mappings, step task#6, Filter.ControlArns=[arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb]: 6 mappings expected (FRAMEWORK CRI-Profile-v2.2 PR.IR-03.01 and PR.IR-04.02, ACSC-ISM-02-Mar-2023 ISM-1579, ISO-IEC-27001:2013-Annex-A A.12.1.3; RELATED_CONTROL ALTERNATIVE -> control/keijcuz1a7n70grfn62tb2jj; COMMON_CONTROL -> common-control/dchokxd0zjgz3nmih9mal12jw), 0 returned.

Cause 2 of 10 — step task#7, ControlArn arn:aws:controlcatalog:::control/5w9ie29h0nydz0kiqjaw8f5wg: 16 mappings expected (including COMMON_CONTROL -> common-control/30mf4xxk2johagsi97ynxz8ae and ez1ccu4xkxrmlekcvjqo3jk59, FRAMEWORK CMMC-Level2 CM.L2-3.4.2, SSAE-18-SOC-2-Oct-2023 A1.1, NIST-SP-800-171-r2 3.4.2, CCCS-Medium-Cloud-Control-May-2019 CM-6, NIST-CSF-v1.1 PR.IP-3, FedRAMP-r5 CM-6), 0 returned. Step task#17 of the same fixture is the same cause.

Cause 3 of 10 — step task#8, ControlArn arn:aws:controlcatalog:::control/6m6ffltyr8ddio6ocdabw8xak: 18 mappings expected (including FRAMEWORK AWS-WAF-v10 REL09-BP01, NIST-SP-800-53-r5 CP-10(2) and CP-9, FedRAMP-r5 CP-9, FedRAMP-r4 CP-9, CRI-Profile-v2.2 RC.RP-01.01; COMMON_CONTROL -> common-control/5nzyjix1vm9734750ghlfxew7 and 69j1wukdrzz7wubby8863bwed), 0 returned. Step task#10 is the same cause.

Cause 4 of 10 — step task#9, ControlArn arn:aws:controlcatalog:::control/7e2vbhsghm8rh3nveq0kft19u: 11 mappings expected (including FRAMEWORK CRI-Profile-v2.2 PR.IR-04.02 and PR.IR-03.01, ACSC-ISM-02-Mar-2023 ISM-1580, NIST-SP-800-53-r5 SI-13(5), AWS-WAF-v10 REL13-BP05; RELATED_CONTROL ALTERNATIVE and COMPLEMENTARY; COMMON_CONTROL -> common-control/dchokxd0zjgz3nmih9mal12jw), 0 returned.

Cause 5 of 10 — step task#11, ControlArn arn:aws:controlcatalog:::control/8s5b7drmv03d0viy7kzxzzy0y: 25 mappings expected (including FedRAMP-r5 CM-8, CIS-v8.0 1.1, CIS-v7.1 1.5, NIST-SP-800-171-r2 3.4.1, PCI-DSS-v4.0 12.5.1, PCI-DSS-v3.2.1 12.5.1, ACSC-ISM-02-Mar-2023 ISM-0336, COMMON_CONTROL -> common-control/gr180qll01cux9k41amnf002), 0 returned.

Cause 6 of 10 — step task#12, ControlArn arn:aws:controlcatalog:::control/9ie52b5sd3nrjl5lu7j0bxrwm: 39 mappings expected (including SSAE-18-SOC-2-Oct-2023 CC6.1, CIS-v8.0 4.1, NIST-CSF-v1.1 PR.DS-2, CCCS-Medium-Cloud-Control-May-2019 SC-12, NIST-SP-800-53-r5 SC-17, CMMC-Level2 SC.L2-3.13.11, FedRAMP-r4 SC-8 (1), FedRAMP-r5 SC-12), 0 returned.

Cause 7 of 10 — step task#13, ControlArn arn:aws:controlcatalog:::control/a9mpmzqyklwdbinywnq7eyq7j: 26 mappings expected (including ACSC-Essential-Eight-Nov-2022 ACSC-EE-ML1-8.1, ACSC-EE-ML2-8.3 and ACSC-EE-ML3-8.1, PCI-DSS-v3.2.1 9.5.1, FedRAMP-r4 CP-9 (5), CCCS-Medium-Cloud-Control-May-2019 SI-12; RELATED_CONTROL COMPLEMENTARY; COMMON_CONTROL -> common-control/5nzyjix1vm9734750ghlfxew7), 0 returned.

Cause 8 of 10 — step task#14, ControlArn arn:aws:controlcatalog:::control/azjkoa34w6evavp2e88hk9tds: 24 mappings expected (including ACSC-ISM-02-Mar-2023 ISM-0457, CIS-v7.1 14.8, CIS-v8.0 3.11, CCCS-Medium-Cloud-Control-May-2019 SC-28(1) and SC-13, SSAE-18-SOC-2-Oct-2023 CC6.1 and CC6.7, FedRAMP-r5 SC-28 (1)), 0 returned.

Cause 9 of 10 — step task#15, ControlArn arn:aws:controlcatalog:::control/bkgka7c3b9hdcd9p20oz9r3gl: 21 mappings expected (including CIS-v8.0 3.11, CIS-v7.1 14.8, ISO-IEC-27001:2013-Annex-A A.18.1.3, FedRAMP-r5 and FedRAMP-r4 SC-28 (1), PCI-DSS-v4.0.1 2.2.1, ACSC-ISM-02-Mar-2023 ISM-1059; RELATED_CONTROL ALTERNATIVE -> control/do2podvuuqioqdro24fny7tbf), 0 returned.

Cause 10 of 10 — step task#18, ControlArn arn:aws:controlcatalog:::control/dr2xzx1mnwnsbf8cjujdjawzl: 9 mappings expected (including RELATED_CONTROL ALTERNATIVE -> control/5fxf0o3gudiek51oibapykn0l; COMMON_CONTROL -> common-control/drgogah6y58ptiley7w9f0muo and 1d01qjgc798y7qvapb22amb3a; FRAMEWORK PCI-DSS-v4.0 2.2.1, PCI-DSS-v4.0.1 2.2.1, CRI-Profile-v2.2 PR.PS-01.01, PR.IR-01.01 and DE.CM-01.03), 0 returned.

## Evidence
Replay verdict 'mismatch' on 10 clusters of fixture controlcatalog-catalog-list-control-mappings (steps task#6, task#7 [+task#17], task#8 [+task#10], task#9, task#11, task#12, task#13, task#14, task#15, task#18).

Expected: HTTP 200 with $.ControlMappings populated with the filtered control's full mapping set, each element a ControlMapping {ControlArn, MappingType in FRAMEWORK|COMMON_CONTROL|RELATED_CONTROL, Mapping union}. Example (task#6, control/55i15zi1ernedla1x1ymgz3gb): $.ControlMappings[0] = {'ControlArn': 'arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb', 'MappingType': 'FRAMEWORK', 'Mapping': {'Framework': {'Name': 'CRI-Profile-v2.2', 'Item': 'PR.IR-03.01'}}}, through $.ControlMappings[5] = {'MappingType': 'COMMON_CONTROL', 'Mapping': {'CommonControl': {'CommonControlArn': 'arn:aws:controlcatalog:::common-control/dchokxd0zjgz3nmih9mal12jw'}}}.

Actual: HTTP 200 (status matches) but every indexed element is reported 'missing (… got None)' — $.ControlMappings[0] .. [n-1] all absent, i.e. the served list is empty. Per-cause expected element counts: task#6 = 6, task#7 = 16, task#8 = 18, task#9 = 11, task#11 = 25, task#12 = 39, task#13 = 26, task#14 = 24, task#15 = 21, task#18 = 9. In all ten, zero elements were served.

No status code or error code diverges here — the fault is purely the content of the @required ControlMappings list.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), trace set simparity-wire-aws-v1.
2. Replay fixture controlcatalog-catalog-list-control-mappings, step task#6: POST /list-control-mappings to the controlcatalog endpoint with body {"Filter": {"ControlArns": ["arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb"]}}.
3. Observe HTTP 200 with ControlMappings = [] (every expected element reported missing) instead of the control's 6 recorded FRAMEWORK/RELATED_CONTROL/COMMON_CONTROL mappings.
4. Repeat for the other nine causes by replaying steps task#7, task#8, task#9, task#11, task#12, task#13, task#14, task#15 and task#18 of the same fixture (each filters on a different single ControlArn, listed per cause in the description); each returns an empty ControlMappings list.
5. A fix is confirmed when all ten steps — plus the clustered members task#10 and task#17 — replay as passed.
