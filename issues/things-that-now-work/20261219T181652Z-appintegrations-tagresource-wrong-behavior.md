Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 660d980a8eebfdbf396c58c52d35123ff529227e

# Tag writes mutate the application record but leave LastModifiedTime and LastModifiedRegion at their pre-change values

_Filed: 2026-12-19T18:16:52Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `660d980a8eebfdbf396c58c52d35123ff529227e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TagResource` and `UntagResource` reach into the stored resource record through `crate::state::tags_of_mut` and mutate the record's `tags` member in place, but neither touches `last_modified_time` or `last_modified_region`. For an Application — the only one of the three taggable resource types whose model exposes those two members — the result is that after a successful `POST /tags/{resourceArn}` (HTTP 204) a later `GetApplication` / `ListApplications` still reports `LastModifiedTime` equal to `CreatedTime` and `LastModifiedRegion` equal to the create's region, i.e. the API reports an application that has never been modified although a caller changed a member of it and the change is visible in the very same response's `Tags` map.

That contradicts the rule this crate states for the same record in two places: the record field's own doc comment in `src/state.rs` says `last_modified_region` is "The region the call that last changed this application was made in" and that "It moves with `ApplicationRecord::last_modified_time` and stays put whenever that does", and the sibling write path `UpdateApplication` implements exactly that — it advances both whenever any stored member actually changed and leaves both alone when nothing did. The tag writes change a stored member and move neither clock, so the two write paths into one `ApplicationRecord` disagree about whether the record's clock tracks changes to the record.

`UntagResource` has the identical gap in the identical place (`src/ops/untag_resource.rs:173-181`), so the fix belongs in both paths; it is described here on `TagResource` because that is the path that adds state a later read reports.

## Evidence

The rule, stated on the record itself — `services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:469-475`:

    /// The region the call that last changed this application was made in — the create's
    /// own region until an update actually changes a member, and that update's region
    /// afterwards (model: `GetApplicationResponse.LastModifiedRegion` and
    /// `ApplicationSummary.LastModifiedRegion`, "The Amazon Web Services Region where
    /// the application was last modified"). It moves with
    /// [`ApplicationRecord::last_modified_time`] and stays put whenever that does.
    pub last_modified_region: String,

and `tags` is a member of that same struct — `src/state.rs:459`:

    pub tags: BTreeMap<String, String>,

The sibling write path that KEEPS the rule — `src/ops/update_application.rs:318-328`:

        // The resource's own clock moves only when the resource did: a request that
        // re-sends what is already stored, or carries no updatable member at all, is
        // accepted and leaves the record, timestamp included, as it was.
        if changed {
            record.last_modified_time = ::std::time::SystemTime::now();
            // The application was last modified HERE, so the region this call was made
            // in is the one a read reports from now on; an update that changed nothing
            // leaves the region it was last modified in alone, exactly as it leaves the
            // timestamp.
            record.last_modified_region = region;
        }

The write path that BREAKS it — `src/ops/tag_resource.rs:176` and `:207-209`, which mutates the same record and stops there:

        let stored = state.tags_of_mut(&input.resource_arn).ok_or_else(|| {
    ...
        for (key, value) in input.tags {
            stored.insert(key, value);
        }

and `src/ops/untag_resource.rs:173` / `:179-181`:

        let stored = state.tags_of_mut(&input.resource_arn).ok_or_else(|| {
    ...
        for key in &input.tag_keys {
            stored.remove(key);
        }

The helper confirms it is the resource's OWN record being changed — `src/state.rs:1280-1283`:

    /// [`Self::tags_of`] for a caller that changes the set: the tag set `TagResource`
    /// merges into and `UntagResource` removes keys from, on the resource's own record,
    /// so a later read of that resource reports the change.
    pub fn tags_of_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {

Test coverage: nothing pins the current behaviour. `grep LastModified tests/` returns no match in `tests/all/resource_tags.rs` at all — the tagging suite never reads a timestamp. The only assertion in the area is `tests/all/applications.rs:303-310`, which is about "an application nothing has updated" (no tag write in that test), and the `LastModifiedRegion` table in `tests/all/application_updates.rs:604-734`, which exercises only `UpdateApplication`.

## Steps to Reproduce

1. POST /applications with {"Name":"tagged","Namespace":"ns","ApplicationSourceConfig":{"ExternalUrlConfig":{"AccessUrl":"https://example.com/a"}}} — note the minted Arn.
2. GET /applications/{Arn} — record the reported CreatedTime, LastModifiedTime and LastModifiedRegion (LastModifiedTime == CreatedTime, as expected for a fresh application).
3. POST /tags/{Arn} with {"tags":{"team":"ops"}} — HTTP 204; the tag write succeeds.
4. GET /applications/{Arn} again — observe Tags now carries {"team":"ops"} (the record did change) while LastModifiedTime is still equal to CreatedTime and LastModifiedRegion is unchanged. Expected per src/state.rs:469-475 and the rule src/ops/update_application.rs:318-328 implements: the clock moves because the record changed.
5. Repeat with DELETE /tags/{Arn}?tagKeys=team — the tag disappears from the GET and both clocks again stay put (src/ops/untag_resource.rs:179-181).
6. GET /applications — ApplicationSummary reports the same stale LastModifiedTime/LastModifiedRegion (src/state.rs:487-498).
