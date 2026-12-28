Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 7a373dd72ab6e7fd4b8ea50bc13f6bf486bb7c5d

# The update suite's census says this service has "two updatable resource kinds", while its model binds four Update* operations and the crate implements all four

_Filed: 2026-12-28T04:48:43Z_
_Operation: UpdateAppInstanceBot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7a373dd72ab6e7fd4b8ea50bc13f6bf486bb7c5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/resource_update.rs` is the crate's dedicated statement of what an update of this service does — it replaces the required `Name`/`Metadata` pair and stamps a last-updated instant "exactly where AWS reports one". Both its module header and the `Kind` enum it tables over state that census as an exhaustive count of the SERVICE's resources: "the two updatable resource kinds of this service" and "The two resources of this service an update operation writes to".

That count is false of this crate. The model binds FOUR `Update*` operations (`smithy_query(query="digest")`: UpdateAppInstance, UpdateAppInstanceUser, UpdateAppInstanceBot, UpdateAppInstanceUserEndpoint), all four are implemented here, and `UpdateAppInstanceBot` is the third resource that writes exactly the pair this suite's rule is about: its handler carries the same `Name` and `Metadata` are both `required`, so an update REPLACES the stored pair comment, and the crate's own record doc states that an `AppInstanceBot` is stamped like an `AppInstanceUser` and unlike an `AppInstance` — the very distinction `Kind::stamped_at_creation` encodes for the two kinds it does list.

So the one file a reader opens to learn "which resources of this service does an update write, and which of them report a last-updated instant before any update?" answers with two of the three, and the kind it leaves out is the one whose stamping differs from the `AppInstance` row sitting next to it. (`UpdateAppInstanceBot`'s own stamping is pinned in a different suite, `tests/all/app_instance_bot_description.rs`, so the behaviour is correct; what is wrong is that this file states the service has two updatable kinds when it has more.)

## Evidence

The census — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/resource_update.rs:11-14:
```
//! The table spans what the rule generalises over: the two updatable resource kinds of
//! this service, the value and size of the pair being written (short, empty metadata,
//! the model's own length bounds, non-ASCII text), and HOW MANY updates a resource has
//! had (never, once, three times).
```
and the same claim on the enum it tables over — tests/all/resource_update.rs:20-30:
```
/// The two resources of this service an update operation writes to, each with the URI
/// space, the response member and the describe path the model binds for it.
///
/// Source: `smithy_query(query="operation",operation="UpdateAppInstance,UpdateAppInstanceUser")`
/// — `PUT /app-instances/{AppInstanceArn}` and `PUT /app-instance-users/{AppInstanceUserArn}`,
/// both answering 200 with the updated resource's ARN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    AppInstance,
    AppInstanceUser,
}
```
The third updatable resource the census omits, writing the very same pair — src/ops/update_app_instance_bot.rs:204-215:
```
        // `Name` and `Metadata` are both `required`, so an update REPLACES the stored
        // pair with what the caller sent. `Configuration` is OPTIONAL: a request that
        // carries one replaces the bot's configuration, and one that carries none leaves
        // the bot with the configuration it already has, which is `required` on the
        // record and so always reportable.
        record.name = Some(input.name);
        record.metadata = Some(input.metadata);
        if let Some(configuration) = input.configuration {
            record.configuration = configuration;
        }
        // Every write to a bot re-stamps its last-updated instant.
        record.last_updated_timestamp = ::std::time::SystemTime::now();
```
The crate's own statement that a bot belongs in this suite's stamping distinction — src/state.rs:268-271:
```
    /// When this bot was last written. Like an [`AppInstanceUserRecord`] and unlike an
    /// [`AppInstanceRecord`], a bot carries a last-updated instant from the moment it
    /// is created, which every operation that changes it re-stamps.
    pub last_updated_timestamp: SystemTime,
```
which is the fact the suite encodes for two kinds only — tests/all/resource_update.rs:57-65:
```
    /// Whether a resource of this kind already carries a last-updated instant before
    /// anything has updated it: an `AppInstanceUser` is stamped when it is created, an
    /// `AppInstance` only when it is updated.
    fn stamped_at_creation(self) -> bool {
        match self {
            Self::AppInstance => false,
            Self::AppInstanceUser => true,
        }
    }
```
And the fourth, which also writes a resource of this service on an update — src/ops/update_app_instance_user_endpoint.rs:221-231 (`endpoint.name`, `endpoint.allow_messages`, `endpoint.last_updated_timestamp`).

A grep over the test file confirms no bot row: `grep -n 'Bot' tests/all/resource_update.rs` matches only prose about "both" and the doc at line 25.

Test coverage of the behaviour that is correct and must not change: tests/all/resource_update.rs:144 `an_update_replaces_the_stored_pair_and_stamps_a_last_updated_instant`, and the bot's own stamping in tests/all/app_instance_bot_description.rs:972-1088.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/resource_update.rs:11-14 and :20-30 — both state the service has exactly two resources an update writes to
2. smithy_query(query="digest") on this service's model — four operations are named Update*: UpdateAppInstance, UpdateAppInstanceUser, UpdateAppInstanceBot, UpdateAppInstanceUserEndpoint
3. grep -n 'async fn handle' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/update_app_instance_bot.rs services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/update_app_instance_user_endpoint.rs — both are implemented (no SCAFFOLDED marker)
4. Read src/ops/update_app_instance_bot.rs:204-215 — the bot update replaces the same required Name/Metadata pair and re-stamps the last-updated instant, which is the rule the suite says it generalises over
5. Read src/state.rs:268-271 — the crate states the bot is stamped at creation like a user and unlike an instance, the exact distinction tests/all/resource_update.rs:57-65 tables for two kinds only
6. Expected (by the file's own wording): the census names every resource of this service an update writes to, so the table it anchors is complete. Actual: it names two of them and omits AppInstanceBot, whose stamping differs from the AppInstance row beside it
