Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: f4ff03b27d63bb66cdf7b071dc0915b9dd0a1210

# Renaming an associated record leaves its publicIdentifier naming the old name, which still blocks another record from taking it

_Filed: 2026-12-27T08:32:08Z_
_Operation: UpdateRegistryRecord | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f4ff03b27d63bb66cdf7b071dc0915b9dd0a1210`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A record's public identifier is minted once, by `AssociatePublisher`, from the record's `name` as it stood at that moment, and stored on the association. `UpdateRegistryRecord` renames the record (`record.name = name`) and touches nothing else: it never looks at `state.associations` and nothing recomputes or refuses the stored identifier. From then on every read that reports the record's association — `GetRegistryRecord`, `ListRegistryRecords`, `ListPublisherAssociations` — reports a `publicIdentifier` whose identity segment is a name the record no longer has, contradicting both the model's own description of that segment and the crate's single builder doc.

The stale value is not merely cosmetic: `AssociatePublisher` refuses a new association whose minted identifier is already held, comparing against the stored strings. So after record A (named `foo`) is associated and then renamed to `bar`, a second record genuinely named `foo` cannot be associated with the same publisher — it is refused with "Public identifier urn:air:<domain>:foo is already held by registry record <A's ARN>", naming an identifier A's own name no longer produces, while the identifier A WOULD mint today (`…:bar`) is free and reachable by nothing.

## Evidence

Model, `smithy_query(query="doc", shape="AssociatePublisherResponse", member="publicIdentifier")`: "The public identifier assigned to the registry record. It has the form `urn:air:authority:[category/...]name[:kind]`: … `name` - The registry record's name."

The crate states the same rule for its one builder — src/state/publishers.rs:268-275:
```
/// The public identifier an association assigns a registry record, in the layout the model
/// states for it: `urn:air:[<subdomain>.]<domain>:<namespace>:<identity>[;<kind>]`.
...
/// * the identity is the registry record's name; and
```
and it is minted from the record's name at association time — src/ops/associate_publisher.rs:322 (`let record_name = record.name.clone();`) and :365-371:
```
        let public_identifier = crate::state::public_identifier(
            &publisher.domain,
            input.subdomain.as_deref(),
            input.categories.as_deref().unwrap_or_default(),
            &record_name,
            &record_type,
        );
```
The edit renames and leaves the association alone — src/ops/update_registry_record.rs:527-532:
```
        // PATCH semantics, for every member the operation declares: an omitted member
        // leaves the stored value alone, a member carrying a value replaces it, and a
        // patch wrapper supplied empty unsets the optional field it wraps.
        if let Some(name) = input.name {
            record.name = name;
        }
```
`grep -n 'associations|public_identifier' src/ops/update_registry_record.rs` returns nothing — the handler never reaches the association store, while the reads keep serving it verbatim (src/ops/get_registry_record.rs:294-295 `publisher_association: state.record_publisher_association(&record.record_arn),`, src/ops/list_registry_records.rs:331-332).

The stale string is also the uniqueness key — src/ops/associate_publisher.rs:386-402:
```
        // The public identifier is the record's public-facing name, so two records cannot
        // hold one.
        if let Some(holder) = state
            .associations
            .values()
            .find(|association| association.public_identifier == public_identifier)
```

Test coverage: renames are exercised (tests/all/record_patch_semantics.rs:578-655 "a_rename_is_persisted_and_keeps_record_names_unique_in_the_registry", :1235-1326) and associations are exercised (tests/all/publisher_surface.rs:736-787, :1095-1163), but no test renames a record that holds an association, so nothing pins today's behaviour.

## Steps to Reproduce

1. CreateRegistry and wait for READY; create a record named "foo" of type MCP, submit it and drive it to APPROVED.
2. CreatePublisher for "example.com" and wait until it is ACTIVE.
3. POST /associations with {"recordArn":"<fooArn>","publisherArn":"<publisherArn>"} — note publicIdentifier, whose identity segment is "foo".
4. PATCH /registries/{registryId}/records/{fooId} with {"name":"bar"} and wait for the record to settle.
5. GET /registries/{registryId}/records/{fooId}: the record reports name "bar" while publisherAssociation.publicIdentifier still carries "foo".
6. Create a second record genuinely named "foo", drive it to APPROVED, and POST /associations for it with the same publisher: observe 409 ConflictException "Public identifier urn:air:example.com:foo… is already held by registry record <fooArn>", naming a record whose name is now "bar".
