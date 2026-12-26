Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: d695f3e7c669b72c475d4b6d70e29f86ded1191c

# Two crate docs each claim to be "the one resolution this crate does for a database named by ARN", and one of them routes it through a `RegionState::holds_database` the crate does not have

_Filed: 2026-12-26T08:03:58Z_
_Operation: UpdateApplicationSettings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d695f3e7c669b72c475d4b6d70e29f86ded1191c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, twice and in mutually exclusive terms, which predicate decides whether an ARN names a SAP HANA database of a Region.

`UpdateApplicationSettings` and its suite say the predicate is `state::arn_names_a_database`, and say that the three resource-permission calls reach that same predicate through a method called `RegionState::holds_database`. `RegionState::permission_target` — the method those three calls actually ask through — says the predicate is `RegionState::resolve_database`, and calls THAT "the one resolution this crate does for a database named by ARN".

Both halves cannot be the one resolution, because the two predicates admit different ARN sets: `arn_names_a_database` admits any ssm-sap `database/...` ARN whose Region matches, whether or not any registration derives a database under it, while `resolve_database` only admits an ARN that is already the ARN of a database some registration of the Region derives. And the method the first half names as the bridge between them, `RegionState::holds_database`, does not exist anywhere in the crate — the only occurrence of that identifier in the whole crate is the sentence that names it.

The divergence is observable on the very ARN the suite pins as accepted: `arn:aws:ssm-sap:<region>:<account>:database/connect-no-such-application/TNT7` is taken by `UpdateApplicationSettings` (200), while the three resource-permission calls refuse that same ARN, in the same Region, at the same instant, with `Database ARN '...' is not valid`. The accepted behaviour itself is pinned by a test with a stated reason and is NOT what this reports; what is wrong is the crate's own account of which predicate the two surfaces share, and the dangling method name a maintainer is sent to for it.

## Evidence

The first claim — `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/settings_connection_resolution.rs:17-23`:

    //! Which ARNs name a database of a Region is the one resolution this crate does for a
    //! database named by ARN
    //! (`service_com_amazonaws_ssmsap_ssmsap::state::arn_names_a_database`, which the sibling
    //! resource-permission calls reach through `RegionState::holds_database` and which
    //! `StoredApplication::databases` derives a connection through): an ARN of this service
    //! names the resource its own resource type identifies, and every ARN names a resource of
    //! the Region it embeds.

The same claim at the handler — `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/update_application_settings.rs:209-215`:

    // `DatabaseArn` REPLACES the application's SAP HANA connection, so the value it
    // carries has to name a SAP HANA database of this Region — the one resolution this
    // crate does for a database named by ARN
    // (`crate::state::arn_names_a_database`, which is also the resolution
    // `crate::state::StoredApplication::databases` derives a connection through and
    // which the resource-permission calls ask through
    // `crate::state::RegionState::permission_target`).

The contradicting claim — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2757-2762` (doc of `permission_target`):

    /// Narrower than [`Self::holds_resource`] on purpose: the resource-permission calls
    /// are database-scoped, so the ARN they take has to name one of the databases the
    /// registrations of this Region named ([`Self::resolve_database`], the one resolution
    /// this crate does for a database named by ARN, which is also what `GetDatabase`
    /// reads and `ListDatabases` reports)

and the code under it — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2768-2781`:

    pub fn permission_target(
        &self,
        region: &str,
        arn: &str,
        member_name: Option<&str>,
    ) -> Result<(), ValidationException> {
        if self
            .resolve_database(region, None, None, None, Some(arn))
            .is_some()
        {
            return Ok(());
        }
        Err(invalid_database_arn(member_name, arn))
    }

The two predicates are not the same. `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3525-3529`:

    pub fn arn_names_a_database(region: &str, arn: &str) -> bool {
        arn_names_a_resource_of_region(region, arn)
            && ssm_sap_resource_type(arn)
                .is_none_or(|resource_type| resource_type == ARN_RESOURCE_TYPE_DATABASE)
    }

versus `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2827-2838`, which searches the databases the registrations actually derive:

        applications.into_iter().find_map(|application| {
            application
                .databases(region)
                .into_iter()
                .find(|database| {
                    database_arn.is_none_or(|arn| database.arn == arn)

The bridge method the first claim names does not exist: `grep -rn 'holds_database' services/service-com-amazonaws-ssmsap-ssmsap` returns exactly one line — `tests/all/settings_connection_resolution.rs:20`, the comment itself. The handler the claim is made at refuses through `arn_names_a_database`, `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/update_application_settings.rs:226-235`:

        if let Some(database_arn) = input
            .database_arn
            .as_deref()
            .filter(|arn| !crate::state::arn_names_a_database(&region, arn))

Test coverage of the two sides: `tests/all/settings_connection_resolution.rs:342-349` pins the accepted row "a database ARN of this Region no registration holds" (`database_arn(REGION, "connect-no-such-application", "TNT7")`), and `tests/all/permission_target_rule.rs` / `tests/all/permission_target_scope.rs` pin the permission surface's `Database ARN '...' is not valid` refusal, built by `state.rs:4297-4303`.

## Steps to Reproduce

1. grep -rn 'holds_database' services/service-com-amazonaws-ssmsap-ssmsap — the only hit is the comment at tests/all/settings_connection_resolution.rs:20; no such method is defined on `RegionState`.
2. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2757-2781: the resource-permission calls reach `resolve_database`, not `arn_names_a_database`, and that doc calls `resolve_database` "the one resolution this crate does for a database named by ARN".
3. Read services/service-com-amazonaws-ssmsap-ssmsap/src/ops/update_application_settings.rs:209-235 and tests/all/settings_connection_resolution.rs:17-23: both call `arn_names_a_database` "the one resolution this crate does for a database named by ARN" and claim the resource-permission calls share it.
4. Over the wire, in one Region: register a HANA application, wait for ACTIVATED, then POST /update-application-settings with DatabaseArn = arn:aws:ssm-sap:<region>:<account>:database/connect-no-such-application/TNT7 — answered 200.
5. Immediately POST /get-resource-permission with ResourceArn set to that same ARN — answered 400 ValidationException "Database ARN '...' is not valid", so the two surfaces the comment says share one resolution answer the same ARN differently.
