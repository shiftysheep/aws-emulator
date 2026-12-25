Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 0c44c725fdc019652c0ef0c7a72e219ec1f29b83

# The administrator tear-down never passes through DELETING, although crate::state says the role does

_Filed: 2026-12-25T01:26:25Z_
_Operation: GetAdminAccount | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0c44c725fdc019652c0ef0c7a72e219ec1f29b83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states that tearing the Firewall Manager administrator role down carries it through TWO non-terminal `AccountRoleStatus` values — `PENDING_DELETION` and `DELETING` — before the terminal `DELETED`, and it defines `ROLE_STATUS_DELETING` with a doc describing it as "the other non-terminal status of a tear-down in flight". `default_admin_organization_status` reads it (mapping it to `OFFBOARDING`) and `AdminAccountRecord::is_active_at` is written so a record carrying it still counts as active, so the whole crate is built to carry that status.

But no production path ever writes it. `DisassociateAdminAccount` writes `ROLE_STATUS_PENDING_DELETION` and stamps `removal_due`; `settle_admin_account_at` then jumps straight to `ROLE_STATUS_DELETED` once that instant passes. `AssociateAdminAccount` writes `ROLE_STATUS_READY`. Those three assignments are the only writers of `role_status` in `src/`, so `GetAdminAccount` — the one operation that reports `RoleStatus` — can never answer `DELETING`, and `ListAdminAccountsForOrganization`'s `AdminAccountSummary$Status`, which `admin_account_summaries` derives from the same field through `default_admin_organization_status`, can never reach `OFFBOARDING` by way of that status either.

The effect is that the only in-flight status a caller polling `GetAdminAccount` can ever observe is `PENDING_DELETION`; the second non-terminal status the crate's own constant and the `DISASSOCIATION_SPAN` doc both announce is dead code, reachable only by a test seeding the store directly.

## Evidence

The crate states the rule in two places:

`services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:180-183`:
```
/// `AccountRoleStatus` of an administrator account whose role is being deleted:
/// the other non-terminal status of a tear-down in flight. One of
/// [`crate::ops::types::ACCOUNT_ROLE_STATUS_VALUES`].
pub const ROLE_STATUS_DELETING: &str = "DELETING";
```

`services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:193-196` (the `DISASSOCIATION_SPAN` doc):
```
/// A CHOSEN span, not a documented one: neither the model nor the Firewall
/// Manager documentation states how long tearing the administrator role down
/// takes, only that the role passes through the non-terminal
/// `PENDING_DELETION` / `DELETING` statuses of `AccountRoleStatus` on the way.
```

The code under it breaks that rule — these are the only writes of `role_status` in `src/`:

`services/service-com-amazonaws-fms-awsfms-20180101/src/ops/disassociate_admin_account.rs:352-353`:
```
            admin.role_status = crate::state::ROLE_STATUS_PENDING_DELETION.to_string();
            admin.removal_due = Some(now + crate::state::DISASSOCIATION_SPAN);
```

`services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:1305-1308`:
```
        if !admin.is_active_at(now) && admin.role_status != ROLE_STATUS_DELETED {
            admin.role_status = ROLE_STATUS_DELETED.to_string();
            admin.removal_due = None;
        }
```

`services/service-com-amazonaws-fms-awsfms-20180101/src/ops/associate_admin_account.rs:332`:
```
                    role_status: crate::state::ROLE_STATUS_READY.to_string(),
```

The reader that would report it, `services/service-com-amazonaws-fms-awsfms-20180101/src/ops/get_admin_account.rs:180-183`, reports the stored field verbatim:
```
        Ok(GetAdminAccountOutput {
            admin_account: Some(admin.account_id.clone()),
            role_status: Some(admin.role_status.clone()),
        })
```

A grep of the crate shows `ROLE_STATUS_DELETING` appearing in `src/` only at its definition (state.rs:183) and at `state.rs:2873` (`ROLE_STATUS_PENDING_DELETION | ROLE_STATUS_DELETING => ORGANIZATION_STATUS_OFFBOARDING`) — never on the left of an assignment.

Test coverage: the existing suites seed the status directly into the store rather than reaching it through the API — `tests/all/administrator_gate_clock_reading.rs:282,296`, `tests/all/admin_slot_write_clock_reading.rs:134,146,407` and `tests/all/organization_roster_clock_reading.rs:351,363` all construct `role_status: state::ROLE_STATUS_DELETING`, which is what shows the crate intends the status to be reachable, while no test exercises a `DisassociateAdminAccount` -> `GetAdminAccount` sequence that observes it.

## Steps to Reproduce

1. Start the emulator and call `AssociateAdminAccount` with the organization's management account as `AdminAccount`.
2. Call `GetAdminAccount` — `RoleStatus` is `READY`.
3. Call `DisassociateAdminAccount`.
4. Poll `GetAdminAccount` repeatedly for the whole `DISASSOCIATION_SPAN` (500 ms) and beyond, recording every `RoleStatus` value seen.
5. Observe only `PENDING_DELETION` and then `DELETED`: `DELETING`, which `src/state.rs:183` defines as "the other non-terminal status of a tear-down in flight" and `src/state.rs:195-196` says the role "passes through … on the way", is never reported.
6. Grep the crate for assignments to `role_status` to confirm `ROLE_STATUS_DELETING` has no writer: only `associate_admin_account.rs:332` (`READY`), `disassociate_admin_account.rs:352` (`PENDING_DELETION`) and `state.rs:1306` (`DELETED`) write it.
