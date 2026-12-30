Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: notifications.list-managed-channel-associations-other-configuration-rejected notifications.list-managed-notification-channel-associations-unknown-configuration-not-found
Issue-Shape-Id: com.amazonaws.notifications#Notifications
Issue-Key: notifications.list-managed-channel-associations-other-configuration-rejected|run#17|AssertionError|assert inside == (
Issue-Key: notifications|ListManagedNotificationChannelAssociations|NotImplemented
Issue-Finder-Service: com.amazonaws.notifications#Notifications
Issue-Trace-Services: com.amazonaws.notifications#Notifications
Issue-Commit: 045551c497210c2ed01f2e8456755b1948582a8e

# Implement notifications ListManagedNotificationChannelAssociations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `045551c497210c2ed01f2e8456755b1948582a8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListManagedNotificationChannelAssociations

## Description
`ListManagedNotificationChannelAssociations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-notifications-notifications/src/ops/list_managed_notification_channel_associations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListManagedNotificationChannelAssociations` call, so each one unblocks only when `ListManagedNotificationChannelAssociations` works: `notifications.list-managed-channel-associations-other-configuration-rejected`, `notifications.list-managed-notification-channel-associations-unknown-configuration-not-found`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-notifications-notifications/src/ops/list_managed_notification_channel_associations.rs`. Replaying the corpus, the emulator refused the `ListManagedNotificationChannelAssociations` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_notifications_list_managed_channel_associations_other_configuration_rejected.py", line 128, in run
    assert inside == (
           ^^^^^^^^^^^
AssertionError: the granted managed configuration ARN must reach the lookup; got ('NotImplemented', 'operation ListManagedNotificationChannelAssociations is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the notifications emulator
Call ListManagedNotificationChannelAssociations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
