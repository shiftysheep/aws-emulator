Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: f17b406bcc310dbf6d998459242dec66ebbdf7ef

# Two sibling listings document opposite report orders, and neither is the order their shared BTreeMap walk produces

_Filed: 2026-12-28T05:43:16Z_
_Operation: ListDataIntegrations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f17b406bcc310dbf6d998459242dec66ebbdf7ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has six paginated listings that all walk a `BTreeMap` and report entries in ascending store-key order. Four of them say so correctly ("the deterministic order of the ids this service minted for them"). The remaining two state creation-time orders instead, and they state OPPOSITE ones for code that is identical line for line:

- `ListDataIntegrations` says the page is "oldest position first and in a stable order".
- `ListApplications` says the page is "newest page first by the identity it minted for each".

Neither claim can hold. Both stores are keyed by a freshly minted random v4 `UUID` (`::uuid::Uuid::new_v4()`), and both handlers walk that `BTreeMap` with a plain `.iter()`. A v4 UUID encodes no creation instant, so the ascending lexicographic walk is uncorrelated with the order the resources were created in: for the same set of creates the walk can report them newest-first, oldest-first, or any interleaving. The crate's own store doc states only what is true — "A `BTreeMap` so list order, and therefore pagination, is deterministic" — it claims nothing about creation order.

So a reader of `list_data_integrations.rs` and a reader of `list_applications.rs` are told two contradictory rules about one behaviour, and a maintainer acting on either one (e.g. by sorting the page on `created_time`) would change responses the other doc forbids. The accurate wording the other four listings already use is the one this crate implements.

## Evidence

The claim in this handler (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/list_data_integrations.rs:5-6):
```
//! Reports a page of the stored data integrations, oldest position first and in a
//! stable order, with an opaque `NextToken` when a further page exists. A pure read.
```

The OPPOSITE claim in the sibling listing of the same crate (src/ops/list_applications.rs:5-8):
```
//! Reports the applications this service's store holds, newest page first by the identity it
//! minted for each, so a caller reads back exactly what `CreateApplication` recorded. The
//! record is the only source of every member, so nothing here is computed for the listing
//! alone.
```

The code under both docs is the same ascending `BTreeMap` walk — src/ops/list_data_integrations.rs:181-184:
```
        let mut remaining = state
            .data_integrations
            .iter()
            .filter(|(id, _)| start_at.as_ref().is_none_or(|from| *id >= from));
```
and src/ops/list_applications.rs:187-190:
```
        let mut remaining = state
            .applications
            .iter()
            .filter(|(id, _)| start_at.as_ref().is_none_or(|from| *id >= from));
```

The keys those walks are ordered by carry no creation time — src/ops/create_data_integration.rs:397 and src/ops/create_application.rs:318-322:
```
        // The id is minted, never derived from the request: the model types it as a
        // `UUID` (pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$),
        // so two applications that differ in nothing a client sent still get
        // different ids.
        let id = ::uuid::Uuid::new_v4().to_string();
```

The store's own doc claims only determinism, never a creation order (src/state.rs:1227-1230):
```
    /// Every stored application, keyed by the `UUID` this service minted for it —
    /// the resource's identity in this API, and what both identifier forms resolve
    /// to (see [`Self::application_id`]). A `BTreeMap` so list order, and therefore
    /// pagination, is deterministic.
```

The four sibling listings that word it correctly — src/ops/list_data_integration_associations.rs:6 ("deterministic order of the ids this service minted for them"), src/ops/list_event_integration_associations.rs:6 ("in the deterministic order of the ids this service minted for them"), src/ops/list_application_associations.rs:5-6 ("in the deterministic\n//! order of the association ids"), and src/state.rs:1468-1469 ("in the deterministic\n/// order of the ids this service minted for them").

Test coverage: nothing pins a creation-time order, so correcting the wording leaves every test unchanged. `tests/all/data_integrations.rs:737` and `:780` SORT both the created set and the reported set before comparing (`created.sort();` / `reported.sort();`), and `tests/all/event_integrations.rs:587-600` asserts only "expected every stored name once in name order" — the ascending key walk, not a creation order.

## Steps to Reproduce

1. Start the emulator and POST /dataIntegrations three times, creating integrations A, B then C (each gets a fresh random v4 UUID as its store key).
2. GET /dataIntegrations and record the order of the returned `DataIntegrations` entries.
3. Repeat the whole run several times: the reported order varies with the minted UUIDs and is not "oldest first" as src/ops/list_data_integrations.rs:5-6 states — src/ops/list_data_integrations.rs:181-184 walks `state.data_integrations` (a `BTreeMap` keyed by the UUID minted at src/ops/create_data_integration.rs:397), so the order is lexicographic by that random key.
4. Do the same with POST /applications and GET /applications: the same ascending-key walk (src/ops/list_applications.rs:187-190) is documented as "newest page first" at src/ops/list_applications.rs:5-6 — the opposite of the sibling's claim, from identical code.
5. Compare both with the four sibling listings, which word the same walk as "the deterministic order of the ids this service minted for them" (src/ops/list_data_integration_associations.rs:6).
