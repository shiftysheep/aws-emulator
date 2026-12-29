Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: f36764ec068c7ad9fc84c0b4b99f0337b2f9e324

# DataIntegrationAssociationRecord's timestamp doc claims no output of this service models a timestamp, while the same file reports two

_Filed: 2026-12-28T14:20:21Z_
_Operation: ListDataIntegrationAssociations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f36764ec068c7ad9fc84c0b4b99f0337b2f9e324`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The doc on `DataIntegrationAssociationRecord`'s `created_time`/`last_modified_time` justifies not reporting them with an unqualified census of the WHOLE service: "No output of this service models a timestamp". That is false, and the same file disproves it twenty-odd lines earlier: `ApplicationRecord::to_application_summary` — the projection `ListApplications` answers with — converts and reports `CreatedTime` and `LastModifiedTime`, and `GetApplication` reports the same two. The sibling record in the same file words the identical justification CORRECTLY, scoped to its own resource (`DataIntegrationRecord`: "No `Create`/`Get`/`List` output models a timestamp"), and so does the test suite that drives the clock rule (`tag_write_clock.rs`: "No output of the event or data integration models a timestamp"). So the crate states the rule three times, and exactly one of the three states it as a claim about the service that the crate's own read paths contradict.

The defect is the census, not the behaviour: the association's summary shape genuinely carries no timestamp member, so the field is rightly unreported. But the reason given is the wrong one, and it is the reason a later reader would consult when deciding whether a NEW output member of this resource may report a stored time — the same class of stale/overbroad census this crate has already been corrected for elsewhere (see the open issue on `DataIntegrationRecord`'s timestamp doc still calling `UpdateDataIntegration` "a scaffold stub", two lines above the correctly-scoped sentence).

## Evidence

The overbroad claim — services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:755-758:
```
    /// When this record was created, and when its `ExecutionConfiguration` was last
    /// changed by `UpdateDataIntegrationAssociation`. No output of this service models a
    /// timestamp, so neither is reported; they are part of the record rather than of one
    /// operation's response.
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
```

The same file, reporting two of them — src/state.rs:665-676 (`ApplicationRecord::to_application_summary`, "This record as a `ListApplications` summary"):
```
            created_time: Some(::aws_smithy_types::DateTime::from(self.created_time)),
            last_modified_time: Some(::aws_smithy_types::DateTime::from(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
```
and src/ops/get_application.rs:226-229:
```
            created_time: Some(::aws_smithy_types::DateTime::from(record.created_time)),
            last_modified_time: Some(::aws_smithy_types::DateTime::from(
                record.last_modified_time,
            )),
```

The correctly-scoped wording of the identical justification, same file, src/state.rs:707-711 (`DataIntegrationRecord`):
```
    /// When this record was created, and when it was last changed. No `Create`/`Get`/
    /// `List` output models a timestamp, so neither is reported today; ...
```

and in the suite that tests the clock rule, tests/all/tag_write_clock.rs:11-16:
```
//! An application is the resource type whose model reports both members
//! (`smithy_query(query="operation", operation="GetApplication,ListApplications")`:
//! `LastModifiedTime` and `LastModifiedRegion`), so its cases are read entirely off the
//! wire, through the resource's own reader AND through the listing. No output of the event
//! or data integration models a timestamp, ...
```

The model confirms which side is right: `ApplicationSummary` declares `CreatedTime` ("The time when the application was created.") and `LastModifiedTime`, and `DataIntegrationAssociationSummary` declares none (`smithy_query(query="shape", shape="ApplicationSummary,DataIntegrationAssociationSummary")`).

Test coverage: `tests/all/tag_write_clock.rs` and `tests/all/update_clock.rs` exercise the clock rule and read the application's two timestamp members off the wire; `tests/all/data_integration_associations.rs` exercises the association listing, whose page carries no timestamp. Correcting the sentence changes no response and no test.

## Steps to Reproduce

1. Read services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:755-758 and note the justification "No output of this service models a timestamp".
2. Read src/state.rs:674-676 in the same file (`to_application_summary`, the projection `ListApplications` answers with) and src/ops/get_application.rs:226-229: both report `CreatedTime` and `LastModifiedTime` for an application.
3. Compare with src/state.rs:707-711 and tests/all/tag_write_clock.rs:11-16, which word the same justification scoped to the resource ("No `Create`/`Get`/`List` output", "No output of the event or data integration") rather than to the service.
4. Confirm against the model that `ApplicationSummary`/`GetApplicationResponse` declare timestamp members while `DataIntegrationAssociationSummary` declares none: smithy_query(query="shape", shape="ApplicationSummary,DataIntegrationAssociationSummary").
