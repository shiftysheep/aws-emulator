Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 2b23a5692ae6dedc27ec4538746421a159300b9c

# seed_activities' doc claims every seeded row carries exactly the timestamps its status implies, while the EXPIRING row stores a startedAt its status withholds

_Filed: 2026-12-28T23:14:31Z_
_Operation: GetAccountActivity | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2b23a5692ae6dedc27ec4538746421a159300b9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`seed_activities` in `src/state.rs` is the catalog both activity readers serve from, and its doc states an invariant of every row it builds: "each status carries exactly the timestamps that status implies". The last row it builds breaks that invariant: it is stored with `status: ACTIVITY_STATUS_EXPIRING` and `started_at: Some(..)`, and the crate's own rule for that member (`Activity::reports_started_at`, which the handler filters through) says `startedAt` belongs only to `IN_PROGRESS` or `COMPLETED`. The inline comment directly above that field admits the contradiction in the same breath — "Stored, but a row in this status reports no start ... so this one's is withheld."

Nothing on the wire is wrong today: `GetAccountActivity` filters the stored instant through `reports_started_at()`, so the EXPIRING row's `startedAt` is withheld, and `src/state/activity_timestamp_reporting.rs` pins that. The defect is that the catalog's own description — the thing a later change to the seed or to the reporting rule is checked against — asserts the opposite of what the seed does, and asserts it as an invariant that would make the withholding rule unobservable if it were true. A reader of the doc concludes an EXPIRING row holds no `startedAt` at all, so the rule the handler applies to it looks dead; a reader of the test module's own doc reads the exact opposite ("including the status that reports neither while holding both instants", "Storing both lifecycle instants on every row is what makes the rule observable"). One of the two sentences is wrong, and it is the one in `state.rs` that the seed itself contradicts.

This is not a request to change which timestamps the seed stores or which the reader reports: both are already what the model documents. The defect is the crate stating a rule about its own data that its own data breaks.

## Evidence

The claimed invariant — services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:1185-1187:
```
/// set of rows rather than something derived from traffic — but every row is
/// stored, and both activity readers read these same rows. The statuses span
/// the whole `ActivityStatus` enum so a status filter has something to select,
/// and each status carries exactly the timestamps that status implies.
```

The row that breaks it, same file, state.rs:1601-1608:
```
            status: ACTIVITY_STATUS_EXPIRING.to_string(),
            reward: credit(ACTIVITY_CREDIT),
            estimated_time_to_complete_in_minutes: Some(10),
            expires_at: Some(DateTime::from_secs(secs + 7 * DAY)),
            // Stored, but a row in this status reports no start
            // ([`Activity::reports_started_at`]), so this one's is withheld.
            started_at: Some(DateTime::from_secs(secs - 5 * DAY)),
            completed_at: None,
```
The comment at :1605-1606 is itself the admission that this row's status does NOT imply the timestamp the row carries.

The crate's one statement of which statuses imply `startedAt`, state.rs:356-361:
```
    pub fn reports_started_at(&self) -> bool {
        matches!(
            self.status.as_str(),
            ACTIVITY_STATUS_IN_PROGRESS | ACTIVITY_STATUS_COMPLETED
        )
    }
```
(`EXPIRING` is not among them), applied by the handler at src/ops/get_account_activity.rs:229-231:
```
            started_at: activity
                .started_at
                .filter(|_| activity.reports_started_at()),
```

The in-crate suite states the opposite of the seed doc — src/state/activity_timestamp_reporting.rs:31-32:
```
//! the COMPLETED state". The whole modelled value set is covered, including the status
//! that reports neither while holding both instants.
```
and :50-52:
```
/// Storing both lifecycle instants on every row is what makes the rule observable: a
/// member the status withholds is one the store HAS, so its absence from the response is
/// the reader's doing and not the catalog's.
```

Test coverage: `src/state/activity_timestamp_reporting.rs::the_activity_reader_reports_the_instants_the_row_reports` drives `GetAccountActivity` over a catalog staged with all three instants on every row and asserts `startedAt`/`completedAt` are withheld per status, and `::the_row_reports_the_instants_its_status_documents` asserts the accessors over `seed_activities(now())` for every modelled `ActivityStatus` — so the wire behaviour is pinned and only the seed's own description disagrees.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:1187 — the doc on `seed_activities` asserts "each status carries exactly the timestamps that status implies".
2. Scroll to the last row that function builds, state.rs:1601-1608: its `status` is `ACTIVITY_STATUS_EXPIRING` and its `started_at` is `Some(DateTime::from_secs(secs - 5 * DAY))`.
3. Read the comment the crate put directly above that field (state.rs:1605-1606): "Stored, but a row in this status reports no start ([`Activity::reports_started_at`]), so this one's is withheld." — the row carries a timestamp its status does not imply.
4. Confirm with state.rs:356-361 that `reports_started_at()` admits only `IN_PROGRESS` and `COMPLETED`, so `EXPIRING` implies no `startedAt`.
5. Read src/state/activity_timestamp_reporting.rs:31-32 and :50-52, which state the catalog deliberately stores instants a status withholds — the exact opposite of the sentence in state.rs:1187.
