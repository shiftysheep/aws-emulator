Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-control-mappings
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-control-mappings
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControlMappings|2xx->2xx|$.ControlMappings[*]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 7b7a4dc7c29799ed3cf4a1c0c15df47fb5b2a368

# ListControlMappings serves incomplete control mapping sets, batch 1 of 2

> _Note: this issue was identified against the code base at commit `7b7a4dc7c29799ed3cf4a1c0c15df47fb5b2a368`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControlMappings

## Description
ListControlMappings answers 200 with a ControlMappings list that is a short, partly-wrong subset of the mappings AWS returns for the filtered control. For every control exercised below the request is the same shape: POST /list-control-mappings with Filter.ControlArns=[<control arn>] and no MaxResults, so AWS returns the control's COMPLETE mapping set (the modeled MaxResults range is 1..1000 and every recorded set is far under 1000, so no page boundary is involved and no NextToken is expected). The emulator instead serves whatever few rows its seeded catalog holds for that control, and in several cases rows whose framework name/item or mapping member is not the one AWS reports.

This is ONE defect in the seeded control-mapping dataset, surfacing as 10 separate replay clusters (one per filtered control). The open issue 20261220T134920Z-controlcatalog-list-apis-serve-a-catalog-with-published.md reports the same class of catalog-data gap for ListControls/ListObjectives/ListCommonControls; it does NOT name ListControlMappings and does not carry any of these replay keys, so these causes are net-new.

Cause 1 of 10 — control 1038h7d21e6g8i10g6v3xsssi (fixture controlcatalog-catalog-list-control-mappings, step task#1).
AWS: Smithy: ListControlMappings output ControlMappings (@required list of ControlMapping{ControlArn @required, MappingType @required enum FRAMEWORK|COMMON_CONTROL|RELATED_CONTROL, Mapping @required union Framework|CommonControl|RelatedControl}); FrameworkMappingDetails.Name and .Item are both @required. Recorded behavior: the response carries every mapping the catalog holds for the control, including FRAMEWORK rows for PCI-DSS-v4.0.1 items 8.2.5, 8.3.3 and 8.2.1, CMMC-Level2 AC.L2-3.1.2, PCI-DSS-v3.2.1 6.5.10, CRI-Profile-v2.2 PR.AA-03.01 and SSAE-18-SOC-2-Oct-2023 CC6.1.
Emulator: returns a shorter list: at the positions where AWS reports those PCI-DSS-v4.0.1 rows it reports unrelated rows (AWS-WAF-v10 SEC08-BP04, CCCS-Medium-Cloud-Control-May-2019 AC-12), and from the 22nd element onward it returns nothing at all (12 divergent elements in this cluster).
Why: a client enumerating which compliance-framework requirements a control satisfies sees a control as unmapped to PCI-DSS v4.0.1, CMMC and SOC 2, so compliance-coverage reporting built on the catalog silently under-reports.
Fix: the controlcatalog service's seeded catalog state — the control_mappings rows in crate::state. The handler itself projects and filters correctly.
Traces: controlcatalog-catalog-list-control-mappings#task#1.

Cause 2 of 10 — control 1ks6hwrtiiia8t2djn1iys62x (step task#2).
AWS: as above; the recorded set includes a COMMON_CONTROL row for common-control/1d01qjgc798y7qvapb22amb3a and FRAMEWORK rows PCI-DSS-v4.0.1 1.3.1, NIST-SP-800-171-r2 3.1.3 and 3.13.1, FedRAMP-r4 SC-7 (5) and SC-7 (3), CCCS-Medium-Cloud-Control-May-2019 SC-7(5).
Emulator: substitutes CRI-Profile-v2.2 PR.DS-01.02 / PR.DS-01.01 for the expected COMMON_CONTROL and PCI-DSS-v4.0.1 rows and returns nothing from the 20th element onward (27 divergent elements).
Why: the control's common-control linkage is lost, so a client cannot navigate from a control to the common control it implements.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#2.

Cause 3 of 10 — control 27lgd3oknluio5kzcl324kr0d (step task#3).
AWS: recorded set has FRAMEWORK PCI-DSS-v4.0.1 item 10.4.2 and a COMMON_CONTROL row for common-control/be13otgkbmy60qc52qmdvq7ko.
Emulator: returns CRI-Profile-v2.2 PR.IR-04.01 and a FRAMEWORK row naming framework 'PCI-DSS-v4.0' item '10.4.2' — the framework NAME is the wrong revision string (AWS reports 'PCI-DSS-v4.0.1'), and the COMMON_CONTROL row is absent.
Why: FrameworkMappingDetails.Name is the identifier a client matches on; an off-by-a-revision name makes the mapping unmatchable against the framework the caller asked about.
Fix: same seeded control_mappings dataset (framework name/revision strings).
Traces: controlcatalog-catalog-list-control-mappings#task#3.

Cause 4 of 10 — control 39o509cq5imkyls30q7qc6ynd (step task#4).
AWS: recorded set includes PCI-DSS-v4.0.1 1.3.2, FedRAMP-r4 SC-7, CIS-v8.0 4.4, NIST-SP-800-53-r5 SC-7, a COMMON_CONTROL row for common-control/9vdb29o7zzu3aiwpqh5m35gvq and a RELATED_CONTROL row (control/df2ta5ytg2zatj1q7y5e09u32, RelationType COMPLEMENTARY).
Emulator: reports CIS-v8.0 12.2 and an unrelated RELATED_CONTROL row where those belong, and returns nothing from the 13th element onward (36 divergent elements).
Why: both the framework coverage and the related-control graph for this control are wrong.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#4.

Cause 5 of 10 — control 45du52gha9l59sznumimptmcj (step task#5).
AWS: recorded set has FRAMEWORK PCI-DSS-v4.0.1 item 3.2.1.
Emulator: returns FRAMEWORK PCI-DSS-v3.2.1 item 3.1 in that position — wrong framework revision and wrong item.
Why: the control appears mapped to a superseded PCI-DSS revision and not to the current one.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#5.

Cause 6 of 10 — control 5w9ie29h0nydz0kiqjaw8f5wg (step task#7).
AWS: recorded set includes a COMMON_CONTROL row for common-control/30mf4xxk2johagsi97ynxz8ae plus NIST-SP-800-53-r5 CM-6, CRI-Profile-v2.2 DE.AE-03.01 and PR.IR-04.01, ISO-IEC-27001:2013-Annex-A A.17.2.1, FedRAMP-r4 CM-6 and a RELATED_CONTROL row (control/d5banuw10hyj2nkvb7o95l1br, COMPLEMENTARY).
Emulator: substitutes CMMC-Level2 CM.L2-3.4.2 for the COMMON_CONTROL row and returns nothing from the 9th element onward (9 divergent elements).
Why: as cause 2 — the common-control linkage and most framework rows are missing.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#7.

Cause 7 of 10 — control 6m6ffltyr8ddio6ocdabw8xak (step task#8).
AWS: recorded set includes FedRAMP-r4 and FedRAMP-r5 CP-10 (2), ISO-IEC-27001:2013-Annex-A A.12.3.1, CRI-Profile-v2.2 PR.DS-11.01, CCCS-Medium-Cloud-Control-May-2019 CP-9, ACSC-ISM-02-Mar-2023 ISM-1511, AWS-WAF-v10 REL09-BP03 and a RELATED_CONTROL row (control/kzgddlkjzudxwosju830z1r3, ALTERNATIVE).
Emulator: returns nothing from the 9th element onward — all ten of those mappings are absent.
Why: the backup/recovery control reads as mapped to no framework beyond the first eight rows.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#8.

Cause 8 of 10 — control 7e2vbhsghm8rh3nveq0kft19u (step task#9).
AWS: recorded set includes a COMMON_CONTROL row for common-control/23cq38u90eg87yoc8ctsc25qv, AWS-WAF-v10 PERF05-BP04 and CRI-Profile-v2.2 PR.IR-01.03.
Emulator: returns nothing for those three elements.
Why: under-reported mapping coverage for the control.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#9.

Cause 9 of 10 — control 84nv76hw5unav96w8dhvnx5pw (step task#10).
AWS: recorded set is 18 mappings, starting at element 0: CCCS-Medium-Cloud-Control-May-2019 CP-10(2), a COMMON_CONTROL row for common-control/69j1wukdrzz7wubby8863bwed, a RELATED_CONTROL row (control/4docid6lj7n5tstdmm7btegt1, COMPLEMENTARY), ACSC-ISM-02-Mar-2023 ISM-1515, AWS-WAF-v10 REL09-BP01, FedRAMP-r4 CP-10 (2), FedRAMP-r5 CP-9, CRI-Profile-v2.2 PR.DS-11.01 and more.
Emulator: returns NO mappings at all for this control — every one of the 18 expected elements is missing, i.e. ControlMappings comes back empty for a control AWS maps 18 ways.
Why: the control looks entirely unmapped; a client concludes it belongs to no framework and has no related controls.
Fix: same seeded control_mappings dataset — this control has no rows seeded at all.
Traces: controlcatalog-catalog-list-control-mappings#task#10.

Cause 10 of 10 — control 8s5b7drmv03d0viy7kzxzzy0y (step task#11).
AWS: recorded set includes FedRAMP-r4 CM-8, SSAE-18-SOC-2-Oct-2023 CC6.1, NIST-CSF-v1.1 ID.AM-2 and ID.AM-1, CRI-Profile-v2.2 ID.AM-02.01, AWS-WAF-v10 COST03-BP02, CIS-v8.0 2.1 and a RELATED_CONTROL row (control/c8bwwjy1hoaj184ewfs89142i, ALTERNATIVE).
Emulator: returns nothing from the 9th element onward (17 divergent elements).
Why: as above — inventory-control framework coverage is truncated.
Fix: same seeded control_mappings dataset.
Traces: controlcatalog-catalog-list-control-mappings#task#11.

## Evidence
All ten causes replay POST /list-control-mappings against fixture controlcatalog-catalog-list-control-mappings and compare the ControlMappings list element-by-element. Status matches (expected 200, actual 200) in every cause; the divergence is entirely in the body.

Representative (task#1, control 1038h7d21e6g8i10g6v3xsssi):
  expected $.ControlMappings[1] = {'ControlArn': 'arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi', 'MappingType': 'FRAMEWORK', 'Mapping': {'Framework': {'Name': 'PCI-DSS-v4.0.1', 'Item': '8.2.5'}}}
  actual   $.ControlMappings[1] = {'ControlArn': 'arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi', 'MappingType': 'FRAMEWORK', 'Mapping': {'Framework': {'Name': 'AWS-WAF-v10', 'Item': 'SEC08-BP04'}}}
  expected $.ControlMappings[21] = {... 'Framework': {'Name': 'PCI-DSS-v4.0.1', 'Item': '8.2.1'}}   actual: None (list ends early)
  expected $.ControlMappings[24] = {... 'Framework': {'Name': 'CMMC-Level2', 'Item': 'AC.L2-3.1.2'}}  actual: None

Wrong-framework-revision form (task#3, control 27lgd3oknluio5kzcl324kr0d):
  expected {'Framework': {'Name': 'PCI-DSS-v4.0.1', 'Item': '10.4.2'}}   actual {'Framework': {'Name': 'PCI-DSS-v4.0', 'Item': '10.4.2'}}
(task#5, control 45du52gha9l59sznumimptmcj): expected {'Framework': {'Name': 'PCI-DSS-v4.0.1', 'Item': '3.2.1'}} actual {'Framework': {'Name': 'PCI-DSS-v3.2.1', 'Item': '3.1'}}

Empty-set form (task#10, control 84nv76hw5unav96w8dhvnx5pw): expected 18 mappings beginning at $.ControlMappings[0]; actual None for all 18 — the emulator returns an empty ControlMappings list.

Dropped mapping members: COMMON_CONTROL rows (task#2 common-control/1d01qjgc798y7qvapb22amb3a, task#7 common-control/30mf4xxk2johagsi97ynxz8ae, task#9 common-control/23cq38u90eg87yoc8ctsc25qv) and RELATED_CONTROL rows (task#4 control/df2ta5ytg2zatj1q7y5e09u32 COMPLEMENTARY, task#8 control/kzgddlkjzudxwosju830z1r3 ALTERNATIVE, task#11 control/c8bwwjy1hoaj184ewfs89142i ALTERNATIVE) are absent from the emulator's response.

Request shape in every step: no MaxResults and no NextToken, Filter.ControlArns = the single control ARN above; the modeled MaxListControlMappingsResults range is 1..1000 and all recorded sets are well under 1000, so truncation is not pagination.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a controlcatalog client at its data listener.
2. Replay fixture controlcatalog-catalog-list-control-mappings, steps task#1, task#2, task#3, task#4, task#5, task#7, task#8, task#9, task#10, task#11 (replay_wire_corpus does this).
3. Each step issues POST /list-control-mappings with body {"Filter":{"ControlArns":["arn:aws:controlcatalog:::control/<id>"]}} for the control named in the matching cause, with no MaxResults and no NextToken.
4. Compare the returned ControlMappings list element-by-element with the recorded response: the emulator's list is shorter than AWS's (empty for control 84nv76hw5unav96w8dhvnx5pw), omits COMMON_CONTROL and RELATED_CONTROL rows, and reports framework names of the wrong revision ('PCI-DSS-v4.0' / 'PCI-DSS-v3.2.1' where AWS reports 'PCI-DSS-v4.0.1').

## Resolution

The three defects this report names are closed. A COMMON_CONTROL row is now served under the
identifier the catalog publishes its target under even where this crate holds no entry of the
published ontology for that common control (`PublishedCommonControlRef`, so a row is no longer
dropped for want of a local record); a framework edition that restates a requirement is a row of
its own under its own designator, so a set no longer carries a superseded designator in place of
the current one; and the published rows the catalog answers for the ten filtered controls — the
framework items, the COMMON_CONTROL and RELATED_CONTROL rows this report names, and a whole set
for control 84nv76hw5unav96w8dhvnx5pw, which had none — are recorded in the places the recording
gives them.

Remaining divergence, carried deliberately: each of these publications also holds further
FRAMEWORK rows that no source available in this project names (for step task#1, five positions,
[28] to [32], of a 33-row publication; the other steps' residues are of the same kind). Those rows
stay absent rather than minted: a framework/item pair the catalog never published for a control is
invented compliance evidence, which is the one thing this table must not serve. So the issue's
replay key still reports a divergence on that residue, with no cause of it that the data in reach
could close; it is a catalog-data gap of the same class as
20261220T134920Z-controlcatalog-list-apis-serve-a-catalog-with-published.md rather than a defect
in how a set is projected.
