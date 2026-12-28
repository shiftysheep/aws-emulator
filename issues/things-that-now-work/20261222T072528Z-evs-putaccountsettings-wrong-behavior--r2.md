Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: ba230b9b19033a836757a0cbfcff38a56ff8636e

# A put that names one setting twice re-dates it even when the stored value ends up unchanged, against the rule stated above the loop

_Filed: 2026-12-22T07:25:28Z_
_Operation: PutAccountSettings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ba230b9b19033a836757a0cbfcff38a56ff8636e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsEvsAmazonelasticvmwareserviceState::put_account_settings` walks the request's settings one entry at a time and bumps `StoredAccountSetting::changed_at_ms` on every entry whose value differs from what the slot held AT THAT MOMENT. The doc comment directly above it states the opposite rule for the request as a whole — "A setting whose stored value the request does not change keeps the instant it was last given that value" — and the same comment explicitly contemplates a name carried twice in one request ("which for a name given twice in one request is the LAST value given").

So for a request that names one setting twice, where the LAST value is the one already stored, the per-entry walk writes the intermediate value, bumps the stamp, writes the original value back, and bumps the stamp again. The net effect on `AccountSetting$value` is nothing — `GetAccountSettings` reports exactly what the earlier put left — yet the setting is dated at the instant of this no-op call.

That stamp is not inert: `recompute_environment_checks` reads it as `PortedCoreCount::stated_at_ms`, which `StoredEnvironment::check_impaired_at_ms` folds into the onset of `KEY_COVERAGE`. So the instant `Environment$checks[].impairedSince` dates a core-coverage impairment from can be the instant of a put that set no value, instead of the instant the account really stated the core count — the very thing the comment's closing clause promises ("a check that reads the setting has been reading this value since the earlier put").

## Evidence

The rule, stated in this crate on the function the handler calls — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:3820-3829:

```
    /// "EVS settings included in the request are created or overwritten. Settings
    /// omitted from the request retain their current values." (`PutAccountSettings`
    /// doc.) The answer is "the settings … that were modified in this request"
    /// (`PutAccountSettingsResponse$settings` doc): one entry per name the request
    /// carried, in the order the request first named it, carrying the value now stored —
    /// which for a name given twice in one request is the LAST value given, since that
    /// is the one the overwrite left behind.
    ///
    /// A setting whose stored value the request does not change keeps the instant it was
    /// last given that value ([`StoredAccountSetting::changed_at_ms`]): a put that writes
    /// the value already held changes no fact, and a check that reads the setting has
    /// been reading this value since the earlier put.
```

and the body right under it, which decides "changed" per ENTRY rather than per REQUEST — state.rs:3842-3853:

```
        for setting in requested {
            let stored = held
                .entry(setting.name.clone())
                .or_insert_with(|| StoredAccountSetting {
                    value: setting.value.clone(),
                    changed_at_ms: at_ms,
                });
            if stored.value != setting.value {
                stored.value = setting.value.clone();
                note_modified_at(&mut stored.changed_at_ms, at_ms);
            }
        }
```

With a slot holding `"1"` at `T0` and a request `[("vcfPortedCoreCount","2"), ("vcfPortedCoreCount","1")]` at `T1`: entry 1 takes the `!=` arm (`"1" != "2"`) and bumps the stamp to `T1`; entry 2 takes it again (`"2" != "1"`) and writes `"1"` back. The stored value is what `T0` left; the stamp is `T1`.

The handler that calls it — src/ops/put_account_settings.rs:204-208:

```
        let modified = state.put_account_settings(&region, &input.settings);
        // `vcfPortedCoreCount` is what the environments of this Region check their
        // deployed cores against, so writing a setting changes a check input of every one
        // of them: their checks are recomputed from the settings this call leaves behind.
        state.recompute_environment_checks();
```

Where the stamp is read back as a check input — state.rs:3408-3422 (`setting.changed_at_ms` becomes `PortedCoreCount::stated_at_ms`) and state.rs:2794-2808, which folds it into `KEY_COVERAGE`'s onset:

```
        let ported_stated_at_ms: Vec<i64> = ported_core_count
            .map(|ported| vec![ported.stated_at_ms])
            .unwrap_or_default();
...
                CHECK_TYPE_KEY_COVERAGE,
                key_coverage,
                Self::check_impaired_at_ms(own_changed_at_ms, &ported_stated_at_ms),
```

Test coverage: `tests/all/account_settings.rs:170-175` exercises exactly this input shape —

```
        Step {
            case: "the same name twice in one call keeps the last value given",
            put: vec![setting(name, "1"), setting(name, "2")],
            modified: vec![setting(name, "2")],
            held: vec![setting(name, "2")],
        },
```

and the loop at account_settings.rs:187-219 then REPEATS that same call, which is the no-op-net-effect case (stored `"2"` → `"1"` → `"2"`). It asserts only the reported and held VALUES, never the stamp, so nothing in the crate states a reason for the re-dating. `tests/all/check_impairment_onset.rs` pins the onset only for puts that really change the value (`put_ported_cores`, check_impairment_onset.rs:131).

## Steps to Reproduce

1. Call PutAccountSettings in region R with settings=[{"name":"vcfPortedCoreCount","value":"1"}]; the store now holds value "1" with changed_at_ms = T0.
2. Wait a few milliseconds so the wall clock advances past T0.
3. Call PutAccountSettings in the same Region with settings=[{"name":"vcfPortedCoreCount","value":"2"},{"name":"vcfPortedCoreCount","value":"1"}] at T1.
4. Observe that the response reports value "1" and GetAccountSettings reports "1" — the stored value is exactly what step 1 left, so "the request does not change" the stored value (state.rs:3826).
5. Inspect the stored record: account_settings["R"]["vcfPortedCoreCount"].changed_at_ms is T1, not the T0 the doc says it keeps.
6. To see it surface: with an environment in R whose licenseInfo and deployed hosts make KEY_COVERAGE undecided until a host settles, run the duplicate-name put of step 3 in the window where materialise_due_transitions settles that host — the recomputed Environment$checks entry for KEY_COVERAGE then reports impairedSince dated from the no-op put (T1) instead of from the put that really stated the core count (T0).
