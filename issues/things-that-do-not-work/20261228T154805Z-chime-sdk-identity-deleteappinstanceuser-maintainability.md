Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 9b5f2612554a261516c9ea7f14e5358355f1f7ad

# State the identity-deletion cascade once instead of three times in this crate

_Filed: 2026-12-28T15:48:05Z_
_Operation: DeleteAppInstanceUser | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9b5f2612554a261516c9ea7f14e5358355f1f7ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states exactly one rule for what happens in the Amazon Chime family's shared directories when an identity of this service stops existing: the ARN is WITHDRAWN in the shared tag directory with the refusal this service serves for it, the published name is FORGOTTEN in the shared identity-name directory, and every promotion the shared app-instance admin directory holds for that ARN is DEMOTED. The crate writes that rule out three times, character for character, in three separate places — `DeleteAppInstanceUser`, `DeleteAppInstanceBot` and the expiry collection `collect_expired_app_instance_users` — and the expiry module's own header states that it is the same rule ("It therefore cascades exactly as `DeleteAppInstanceUser` does"). Three copies of one four-line rule can drift: a change to which directories an identity's deletion has to reach (or to the order the guards are taken in) has to be made in three files, and a copy that is missed leaves a deleted identity's name, tags or administrator promotion behind in a directory a sibling Chime service reads — which is precisely the failure every one of the three comments says the cascade exists to prevent. Stating it once in `crate::state` (beside `withdrawal_for`, which all three already call) and having the two delete handlers and the collection call that one statement leaves every response and every existing test unchanged: the three bodies are already byte-identical apart from the local name of the ARN.

## Evidence

Copy 1 — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/delete_app_instance_user.rs:235-247:
```
        let withdrawal = crate::state::withdrawal_for(&state, &input.app_instance_user_arn);
        tag_directory
            .lock()
            .withdraw(&input.app_instance_user_arn, withdrawal);
        name_directory.lock().forget(&input.app_instance_user_arn);
        ...
        let _demoted = admin_directory
            .lock()
            .demote_identity(&input.app_instance_user_arn);
```

Copy 2 — src/ops/delete_app_instance_bot.rs:237-249, the same four statements with the bot's ARN:
```
        let withdrawal = crate::state::withdrawal_for(&state, &input.app_instance_bot_arn);
        tag_directory
            .lock()
            .withdraw(&input.app_instance_bot_arn, withdrawal);
        name_directory.lock().forget(&input.app_instance_bot_arn);
        ...
        let _demoted = admin_directory
            .lock()
            .demote_identity(&input.app_instance_bot_arn);
```
(The three doc comments above them are duplicated verbatim too: delete_app_instance_user.rs:183-201 and delete_app_instance_bot.rs:183-201 are the same sentences — "A deleted identity leaves no published name behind either…" / "Nor does a deleted identity administer anything…".)

Copy 3 — src/state/user_expiration.rs:184-187:
```
        let withdrawal = withdrawal_for(&store, &arn);
        tag_directory.lock().withdraw(&arn, withdrawal);
        name_directory.lock().forget(&arn);
        let _demoted = admin_directory.lock().demote_identity(&arn);
```

The crate's own statement that these are ONE rule, not three — src/state/user_expiration.rs:33-38:
```
//! What the collection has to reach is wider than this store: a deleted identity leaves no
//! tags, no published name and no administrator promotion behind, which live in the
//! directories the chime family shares. It therefore cascades exactly as
//! `DeleteAppInstanceUser` does — the record removed from this store, the ARN withdrawn in
//! the shared tag directory, the published name forgotten, every promotion of the identity
//! demoted — because the resource is gone for the same reason either way.
```
and the delete handler's own framing of each half as the crate's single rule — src/ops/delete_app_instance_user.rs:240-244: "// A promotion cannot outlive the identity it was given to, so every record the\n// directory holds for this ARN goes…".

Test coverage that pins all three copies and would be unchanged by the fix:
* tests/all/deleted_identity_tagging.rs:14-19 — "RULE under test: the member that OWNS a Chime resource records in the family's shared ARN-keyed directory — with the error class, the `Code` and the sentence IT serves — both ways an ARN of its own can name no live resource…" (the withdrawal half, over both delete handlers).
* tests/all/app_instance_admin_demotion.rs:771 — "RULE: a recorded promotion is a record OF the identity it names, so it cannot outlive" (the demote half).
* tests/all/user_expiration_settings.rs:762-764 — "RULE: an expired user is deleted with everything it owned — the id it occupied under its parent is free for another create, and the tags its ARN carried are gone, exactly as for a user deleted through `DeleteAppInstanceUser`." (the third copy, stated against the first).

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/delete_app_instance_user.rs and read lines 235-247.
2. Open src/ops/delete_app_instance_bot.rs and read lines 237-249 — the same four statements, differing only in the local ARN binding.
3. Open src/state/user_expiration.rs and read lines 184-187 — the same four statements a third time, with the module header at lines 33-38 stating they are `DeleteAppInstanceUser`'s cascade.
4. grep for `demote_identity` across this crate's src/: it matches exactly those three call sites, each preceded by its own copy of the withdraw/forget pair.
5. Note that a change to the cascade (another shared directory, another lock order) must be made in three files, and that nothing in the crate makes a missed copy fail to compile.
