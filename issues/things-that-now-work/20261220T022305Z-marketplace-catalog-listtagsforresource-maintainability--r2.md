Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 2aff30481b9565f73c476314939cd35b231925c2

# Resolve a CatalogResource to its held record once, instead of open-coding the same three-arm lookup in four places

_Filed: 2026-12-20T02:23:05Z_
_Operation: ListTagsForResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2aff30481b9565f73c476314939cd35b231925c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "which stored record a resource ARN names" — the three resource kinds this catalog has, plus the guard that an entity record whose `EntityType` is not the one the ARN carries is NOT that resource — is implemented four separate times in `src/state.rs`: once as the equality question (`held_resource` / `holds_resource`) and three more times as open-coded `match resource { Entity{..} => entities.get(id).filter(type matches), ChangeSet{..} => change_sets.get(id), Assessment{..} => assessments.get(id) }` arms in `stored_resource_arn`, `resource_tags` and `resource_tags_write`. The three copies differ only in what they project out of the record (`arn`, `&[Tag]`, `&mut Vec<Tag>` + last-modified), so they are the same resolution written three times and can drift independently — dropping the `entity_type` filter from one of them would silently report or write the tags of a record the ARN does not name, and the compiler would not notice.

That the duplication is live rather than theoretical is visible in `ListTagsForResource`, whose handler calls two of the copies back to back on the same `resource` to build one answer: it walks the same resolution twice per request and then re-checks the same existence question twice (`(Some(arn), Some(tags))`).

The fix is a single resolver (one function answering the held record, or a small enum over the three kinds) that `stored_resource_arn`, `resource_tags`, `resource_tags_write` and `holds_resource` all go through — exactly as this crate already does for the ARN check (`check_resource_arn`), the page size (`page_size`), the page token (`page_offset`), the sort attribute (`sort_attribute`) and the filter rule (`filter_predicates`), each of which the crate states is "the one place that decision is made". No response changes and no existing test changes.

## Evidence

The rule, stated once with the entity-type guard — `src/state.rs:2398-2406`:
```
    /// Whether this store holds the resource a resource ARN named.
    ///
    /// An entity's ARN names its `EntityType` as well as its id, so a record
    /// whose type is not the one the ARN carries is NOT the resource that ARN
    /// names.
    pub fn holds_resource(&self, resource: &CatalogResource) -> bool {
        self.held_resource(resource.id())
            .is_some_and(|held| &held == resource)
    }
```

Copy 1 — `src/state.rs:2488-2502`:
```
    pub fn stored_resource_arn(&self, resource: &CatalogResource) -> Option<&str> {
        match resource {
            CatalogResource::Entity { entity_type, id } => self
                .entities
                .get(id)
                .filter(|held| &held.entity_type == entity_type)
                .map(|held| held.arn.as_str()),
            CatalogResource::ChangeSet { id } => {
                self.change_sets.get(id).map(|held| held.arn.as_str())
            }
            CatalogResource::Assessment { id } => {
                self.assessments.get(id).map(|held| held.arn.as_str())
            }
        }
    }
```

Copy 2 — the same three arms and the same filter, projecting tags instead — `src/state.rs:2507-2521`:
```
    pub fn resource_tags(&self, resource: &CatalogResource) -> Option<&[Tag]> {
        match resource {
            CatalogResource::Entity { entity_type, id } => self
                .entities
                .get(id)
                .filter(|held| &held.entity_type == entity_type)
                .map(|held| held.tags.as_slice()),
            CatalogResource::ChangeSet { id } => {
                self.change_sets.get(id).map(|held| held.tags.as_slice())
            }
            CatalogResource::Assessment { id } => {
                self.assessments.get(id).map(|held| held.tags.as_slice())
            }
        }
    }
```

Copy 3 — again, mutably — `src/state.rs:2526-2535`:
```
    pub fn resource_tags_write(
        &mut self,
        resource: &CatalogResource,
    ) -> Option<ResourceTagsWrite<'_>> {
        match resource {
            CatalogResource::Entity { entity_type, id } => self
                .entities
                .get_mut(id)
                .filter(|held| &held.entity_type == entity_type)
                .map(|held| ResourceTagsWrite {
```

Two of the copies driven back to back for one answer — `src/ops/list_tags_for_resource.rs:175-183`:
```
        let (Some(arn), Some(tags)) = (
            store.stored_resource_arn(&resource),
            store.resource_tags(&resource),
        ) else {
            return Err(ListTagsForResourceErrorModeled::ResourceNotFoundException(
                crate::state::resource_not_found(&resource),
            )
            .into());
        };
```

The crate's own stated standard for cross-operation decisions, for contrast — `src/state/arns.rs:86-91` on `service_arn`: "This is the one place this service decides what an ARN of its own namespace is, so every surface addressed by one ([`assessment_id_of`], [`is_resource_arn`], [`parse_resource_arn`]) agrees on the question".

Test coverage that pins every response the refactor must leave unchanged:
- `tests/all/shared_service_arn_fields.rs:515` — "case {case:?}: ListTagsForResource must report the stored record of the ..." (the entity-type guard, across the entity / change set / assessment ARNs);
- `tests/all/resource_policy_entity_only.rs:577,585` — ListTagsForResource reports the written tag and the stored ARN;
- `tests/all/resource_policy_held_kind_contradiction.rs:559-566` — an assessment ARN is still held under the ARN the service minted;
- `tests/all/tagging_restamps_last_modified.rs:162` and `tests/all/tag_set_uniqueness.rs:165,386` — the write handle's restamp and tag-set behaviour;
- `tests/all/minted_arn_is_addressable.rs:318,325` — ListTagsForResource serves the resource a minted ARN names and answers the record's ARN.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs` and read `holds_resource` (2398), `stored_resource_arn` (2488), `resource_tags` (2507) and `resource_tags_write` (2526) in sequence: the same three-kind match and the same `.filter(|held| &held.entity_type == entity_type)` entity guard appear in each.
2. Open `src/ops/list_tags_for_resource.rs:175` and see one handler call two of those copies on the same `resource` to assemble a single answer.
3. Delete the `.filter(|held| &held.entity_type == entity_type)` line from `resource_tags` alone and rebuild: the crate still compiles, and `holds_resource` / `stored_resource_arn` / `resource_tags_write` still carry the guard — the copies have drifted with nothing to stop them.
4. Confirm the fix is response-neutral by running the suites that pin these answers: `tests/all/shared_service_arn_fields.rs`, `tests/all/resource_policy_entity_only.rs`, `tests/all/tag_set_uniqueness.rs`, `tests/all/tagging_restamps_last_modified.rs`, `tests/all/minted_arn_is_addressable.rs`.
