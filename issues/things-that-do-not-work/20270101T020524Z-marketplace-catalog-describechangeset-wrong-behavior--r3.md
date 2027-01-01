Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 97f257fd94bf39e37b88f6ac29f5868391e80cce

# DescribeChangeSet reports a change reference as ChangeSummary$Entity$Identifier, a value that member cannot hold

_Filed: 2027-01-01T02:05:24Z_
_Operation: DescribeChangeSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `97f257fd94bf39e37b88f6ac29f5868391e80cce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ChangeRecord::to_summary` echoes `Entity$Identifier` exactly as it was submitted. One of the two forms this service accepts for that member is the change reference `$<ChangeName>.Entity.Identifier`, by which one change names the entity another change of the same change set acts on. That form is accepted on input deliberately (the crate documents it as wider than the modelled pattern), but it is then reported back by `DescribeChangeSet` in `ChangeSummary$Entity$Identifier`, whose target shape `Identifier` is `@pattern("^[\w\-@]+$")` — a class that admits neither `$` nor `.`. So a read of such a change set answers a member with a value that member's own modelled shape cannot carry, and the value names no entity at all: it names another CHANGE of the request.

This crate states the opposite rule for itself, and already implements it elsewhere. `AssessmentRecord::reported_delivery_option_id` gates the value it reports on the contract of the member that reports it, with the stated reason that this is done "exactly as an entity's `Name` is"; `ChangeRecord::to_summary` is the path that skips that practice. The crate also already holds the resolved value beside the submitted one (`ChangeRecord::entity_id`, "The entity this change acts on: the id `Entity$Identifier` resolved to"), so nothing about the request has been lost — only the projection reports the unresolved reference.

Note on scope: the sibling member `Entity$Type` is also echoed with the `@version` suffix its own `^[a-zA-Z]+$` pattern excludes, but that echo is pinned by `tests/all/modelled_member_lengths.rs:455-460` with a stated reason ("DescribeChangeSet must report the reference the change set was started with") and the model's own sibling members document the `EntityType@Version` form, so it is NOT what is filed here. No test pins what `Entity$Identifier` reports; `tests/all/change_reference_resolution.rs:457-468` only checks that every submitted change is reported, never the identifier value.

## Evidence

Handler side — the reported value is the submitted one:

- `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/describe_change_set.rs:217`:
  `change_set: Some(record.changes.iter().map(|c| c.to_summary()).collect()),`
- `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:1388-1391` (`ChangeRecord::to_summary`):
  `entity: Some(Entity {` / `r#type: self.entity_type.clone(),` / `identifier: self.entity_identifier.clone(),` / `}),`
- `src/state.rs:1343-1345` (the field it clones):
  `/// `Entity$Identifier` exactly as submitted, which is absent for a change` / `/// that creates an entity.` / `pub entity_identifier: Option<String>,`

The submitted form that the member cannot hold, in the crate's own words:

- `src/state.rs:4051-4056`: "Two alternatives: an entity id optionally at a revision, and the `$<ChangeName>.Entity.Identifier` reference by which one change of a change set names the entity another change of the SAME change set creates. Both are **wider than the modelled `Identifier` `@pattern` (`^[\w\-@]+$`) in the characters they admit (`.` and `/`)** and narrower in their shape"
- `src/state.rs:4063-4064`: `pub const ENTITY_IDENTIFIER_PATTERN: &str = r"(^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9](@\d+)?$)|(^\$[a-zA-Z]{1,72}\.Entity\.Identifier$)";`
- Model: `smithy_query(query="shape", shape="Entity,Identifier")` → `Entity$Identifier` targets `Identifier`, `"pattern": "^[\\w\\-@]+$"`, and `ChangeSummary$Entity` targets that same `Entity` shape.

The rule this crate states for its own answers, and the helper it already applies it with:

- `tests/all/answer_keys_in_the_modelled_key_shape.rs:5-8`: "RULE: **no member of an answer carries a value the member's own modelled shape cannot hold**, and a key of a per-item channel is the exception the service itself makes: the entry is keyed by the value the caller SUBMITTED" — the exception named is the batch-read map key, not the echoed `Entity`.
- `src/state.rs:2223-2226` (`AssessmentRecord::reported_delivery_option_id`): "Judged here as well as on the write path, exactly as an entity's `Name` is ([`details_defects`] fails the change set and [`EntityRecord::summary_name`] drops the value): **a value a reporting member cannot hold is reported by no projection of this record.**"

The resolved value the record already holds:

- `src/state.rs:1352-1359`: "/// The entity this change acts on: the id `Entity$Identifier` resolved to, /// or the id reserved for the entity the change creates." … `pub entity_id: String,`

Test coverage: the reference form is exercised end to end on the input side (`tests/all/change_reference_resolution.rs:6-11`, `tests/all/pair_uniqueness_under_every_intent.rs:305-364`, `tests/all/handler_judged_shape_members.rs:298`), but no suite asserts what `DescribeChangeSet` reports for `/ChangeSet/<n>/Entity/Identifier`.

## Steps to Reproduce

1. POST /StartChangeSet with Catalog=AWSMarketplace and two changes: (1) {"ChangeType":"CreateProduct","ChangeName":"create","Entity":{"Type":"AmiProduct@1.0"},"Details":"{\"ProductTitle\":\"t\"}"} and (2) {"ChangeType":"UpdateInformation","Entity":{"Type":"AmiProduct@1.0","Identifier":"$create.Entity.Identifier"},"Details":"{\"ShortDescription\":\"d\"}"} — accepted, since the reference form is one of the two forms `is_entity_identifier` admits
2. GET /DescribeChangeSet?catalog=AWSMarketplace&changeSetId=<the returned ChangeSetId>
3. Read `/ChangeSet/1/Entity/Identifier` in the answer: it is the string `$create.Entity.Identifier`
4. Check that string against the modelled `Identifier` pattern `^[\w\-@]+$` (the shape `ChangeSummary$Entity$Identifier` targets): both `$` and `.` are outside that character class, so the answer carries a value the member's own shape cannot hold — the case `tests/all/answer_keys_in_the_modelled_key_shape.rs:5-8` states no answer member may be in, and which `src/state.rs:2223-2226` already gates elsewhere
