Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 4ba673e57975fcc1ef5dd70bb52e4daba37ad9d9

# The state module's census of the shared Chime directories omits the shared app-instance directory it defines itself

_Filed: 2026-12-27T06:19:05Z_
_Operation: DeleteAppInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4ba673e57975fcc1ef5dd70bb52e4daba37ad9d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` is this crate's single statement of what state this service keeps, and its module header doubles as the census of which state lives OUTSIDE the per-service struct because another Chime member reads or writes it too. That census is an explicit count — "Two things ... A third" — and it names three directories: the app-instance ADMIN directory (`app_instance_admins`), the family's ARN-keyed TAG directory (`chime_tags`) and the family's identity NAME directory (`identity_names`).

There is a FOURTH, defined in the very same file 860 lines below the header: `published_app_instances`, the family's shared `ChimeAppInstanceDirectory`, whose own doc states exactly the property the header's census is built on — the ARN of every instance this service holds is published there because "The engine keys state by TYPE, so the sibling cannot read this store". `DeleteAppInstance` resolves all FOUR of those directories, side by side, before it takes the store guard, and `CreateAppInstance` publishes into it and rolls that publication back; its lock discipline is important enough to carry a dedicated concurrency test. So the one place a reader goes to learn "which shared stores does this service touch, and in what order must they be locked?" under-reports them by one, and the directory it leaves out is the one whose lock order against the tag directory the crate has already had wrong once (see the fixed issue `20261209T154555Z-chime-sdk-identity-createappinstance-wrong-behavior--r2`). The next auditor of that invariant is handed an incomplete list.

## Evidence

The census — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:36-42:
```
//! Two things this service reads are NOT in the struct below, because another Chime
//! service reads or writes them too and the engine keys state by type: the app-instance
//! ADMIN directory ([`app_instance_admins`]) and the family's ARN-keyed TAG directory
//! ([`chime_tags`]). A third, the family's identity NAME directory
//! ([`identity_names`]), is one this service WRITES for a sibling to read: the name an
//! `AppInstanceUser` or `AppInstanceBot` carries is reported by Chime SDK Messaging on
//! every channel participant, which cannot see the records below.
```

The fourth directory the same file defines — src/state.rs:902-921:
```
/// The SHARED Chime APP-INSTANCE directory in the shared engine: call it with a handler's
/// `&*self.engine`.
///
/// An `AppInstance` is this service's resource, and it is also the SCOPE a sibling's routes
/// are addressed in ... so the ARN of
/// every instance this service holds, and of every one it has stopped holding, is PUBLISHED
/// here ([`::service_common::chime_app_instances::ChimeAppInstanceDirectory`]). The engine
/// keys state by TYPE, so the sibling cannot read this store ...
/// LOCK ORDER: a writer takes [`service_state`] first and this directory second, and no
/// reader holds this one while taking another store, so the order cannot invert.
...
pub fn published_app_instances<Eng: Send + Sync + 'static>(
```

The handler that proves the count is four, not three — src/ops/delete_app_instance.rs:174-206 resolves, in order: `crate::state::chime_tags` (174), `crate::state::identity_names` (182), `crate::state::app_instance_admins` (190) and
```
        let instance_directory =
            crate::state::published_app_instances(&*self.engine).ok_or_else(|| {
                DeleteAppInstanceErrorModeled::ServiceFailureException(ServiceFailureException {
                    code: Some("ServiceFailure".to_string()),
                    message: Some("the AppInstance directory is unavailable".to_string()),
                })
            })?;
```
(src/ops/delete_app_instance.rs:200-206), and writes it at src/ops/delete_app_instance.rs:294 `let _withdrawn = instance_directory.lock().withdraw(&input.app_instance_arn);`

The same directory on the create side — src/ops/create_app_instance.rs:177-183 (`crate::state::published_app_instances(&*self.engine)`) and src/ops/create_app_instance.rs:267 `instance_directory.lock().publish(&arn);`

Test coverage of the behaviour (which is correct and must not change): src/ops/create_app_instance.rs:417 `the_create_holds_one_shared_directory_at_a_time` (pins the lock discipline between the tag directory and this very app-instance directory) and tests/all/app_instance_lifecycle.rs:1024 `delete_removes_the_resource_and_cascades_to_its_users`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:36-42 — the header enumerates the shared state outside the struct as exactly three directories ("Two things ... A third")
2. grep -n 'pub fn app_instance_admins\|pub fn chime_tags\|pub fn identity_names\|pub fn published_app_instances' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs — four shared-directory accessors are defined (834, 864, 888, 921)
3. grep -n 'crate::state::\(chime_tags\|identity_names\|app_instance_admins\|published_app_instances\)' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/delete_app_instance.rs — one handler resolves all four
4. Expected (by the header's own count): the census names every shared directory this service reads or writes, so the lock-order audit it anchors is complete. Actual: `published_app_instances` is absent from it, although the same file documents it as shared-by-type with a lock order of its own.
