// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of
//! `ses.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it and from where a logging trail delivers it.
//!
//! Every control-plane call of an account is a management event — read-only calls
//! included — which makes the recording a property of SERVING a call and not of any one
//! operation, so it is not written per handler. The shared wrapper
//! ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last; this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region and the account the call was served for;
//! * the SESSION a call made with temporary credentials was made BY; and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every request this service serves reaches that table, because it is the routing table
//! this service's definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`], nested inside this service's
//! own error-envelope wrapper), so no request can be served by a path that records nothing.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper
//! drops it, because event history is the record of the calls an account's APIs actually
//! served.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: ses.amazonaws.com` (the `<arnNamespace>.amazonaws.com`
/// form CloudTrail stamps on every event of this API).
pub const EVENT_SOURCE: &str = "ses.amazonaws.com";

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail reads, and the sessions it names come from the directory in that same engine
/// — so it is generic over the engine type exactly as the service is.
pub struct EmailAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> EmailAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for EmailAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in the log by definition, so
            // it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's.
        // The guard is BOUND rather than used as a temporary: a local is released before
        // the handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session: the shared store the minting service wrote it to.
        session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read the way every handler of this service
        // reads it — which is also the Region every identity ARN of this account is in.
        crate::state::region_from_request(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in
    // an event's `Resources` are not this service's to invent — a record naming a resource
    // nothing measured would be reported to a lookup by `ResourceName` as fact — so a
    // record of a call to this service carries the call, its parameters and its outcome,
    // and no resource list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        // This service's model declares no `@sensitive` member at all, so no value of a
        // request or an answer is replaced by the redaction literal.
        &[]
    }
}

/// The account's MANAGEMENT-EVENT (audit) log in the shared engine — the one store
/// CloudTrail's `LookupEvents` reads: call it with `&*engine`.
///
/// A SHARED type ([`service_common::management_events::ManagementEventLog`]) and not a
/// field of this service's own state, because the service that SERVES a call is the one
/// that knows the call happened while the service that REPORTS it is CloudTrail; the engine
/// keys state by TYPE, so a copy of its own here would be invisible to that reader.
pub fn management_event_log<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ManagementEventLog>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ManagementEventLog>)
}

/// The account's SESSION directory in that same shared engine: the sessions the token
/// service minted, each keyed by the access key id it was minted under, which is what lets a
/// record of a call made with one name the session it was made by.
///
/// A SHARED type, for the same reason as the log above: the service that MINTS a session and
/// the services that record the calls made WITH it are not the same service.
fn session_audit_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::management_events::SessionAuditDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::management_events::SessionAuditDirectory,
            >,
        )
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in:
/// this service speaks `awsQuery` (not the EC2 dialect), which is the same value the
/// generated per-operation shim passes.
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

/// A call that only REPORTS state, as the table's rows name that kind.
const fn reports() -> CallKind {
    CallKind::Reporting
}

/// A call that CHANGES the account's resources.
const fn mutates() -> CallKind {
    CallKind::Mutating
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports`
/// for an operation that only REPORTS state, `mutates` for one that CHANGES the account's
/// resources — which is the event's `readOnly`, and what a lookup can filter on.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
            );
        )*
    }};
}

/// Serve one operation of this service audited, exactly as `audited!` does, with the audited
/// call itself served behind the layer that admits the role a receipt rule's `ConnectAction`
/// names ([`super::connect_action_role_arn`]).
macro_rules! serving_the_connect_role_it_reads {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| {
                    super::connect_action_role_arn::ServedPastTheWalk::new(audited)
                },
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here, the ones this emulator has not implemented included: a stub answers
/// 501 and the wrapper records nothing for it, so an operation implemented later is
/// auditable the moment it serves a call rather than when someone remembers to add it.
///
/// The kind per row is the operation's own semantics: `reports` for the `Describe*`, `Get*`
/// and `List*` readers and for the template render, which answer a question and change
/// nothing, and `mutates` for every operation that creates, replaces, orders, verifies or
/// removes a resource of the account — and for every send, which hands a message to the
/// account's sending pipeline and draws on its quota.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(EmailAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, QUERY_ENVELOPE);
    audited!(
        table, engine,
        clone_receipt_rule_set::CloneReceiptRuleSet => mutates,
        create_configuration_set::CreateConfigurationSet => mutates,
        create_configuration_set_event_destination::CreateConfigurationSetEventDestination => mutates,
        create_configuration_set_tracking_options::CreateConfigurationSetTrackingOptions => mutates,
        create_custom_verification_email_template::CreateCustomVerificationEmailTemplate => mutates,
        create_receipt_filter::CreateReceiptFilter => mutates,
        create_receipt_rule_set::CreateReceiptRuleSet => mutates,
        create_template::CreateTemplate => mutates,
        delete_configuration_set::DeleteConfigurationSet => mutates,
        delete_configuration_set_event_destination::DeleteConfigurationSetEventDestination => mutates,
        delete_configuration_set_tracking_options::DeleteConfigurationSetTrackingOptions => mutates,
        delete_custom_verification_email_template::DeleteCustomVerificationEmailTemplate => mutates,
        delete_identity::DeleteIdentity => mutates,
        delete_identity_policy::DeleteIdentityPolicy => mutates,
        delete_receipt_filter::DeleteReceiptFilter => mutates,
        delete_receipt_rule::DeleteReceiptRule => mutates,
        delete_receipt_rule_set::DeleteReceiptRuleSet => mutates,
        delete_template::DeleteTemplate => mutates,
        delete_verified_email_address::DeleteVerifiedEmailAddress => mutates,
        describe_active_receipt_rule_set::DescribeActiveReceiptRuleSet => reports,
        describe_configuration_set::DescribeConfigurationSet => reports,
        describe_receipt_rule::DescribeReceiptRule => reports,
        describe_receipt_rule_set::DescribeReceiptRuleSet => reports,
        get_account_sending_enabled::GetAccountSendingEnabled => reports,
        get_custom_verification_email_template::GetCustomVerificationEmailTemplate => reports,
        get_identity_dkim_attributes::GetIdentityDkimAttributes => reports,
        get_identity_mail_from_domain_attributes::GetIdentityMailFromDomainAttributes => reports,
        get_identity_notification_attributes::GetIdentityNotificationAttributes => reports,
        get_identity_policies::GetIdentityPolicies => reports,
        get_identity_verification_attributes::GetIdentityVerificationAttributes => reports,
        get_send_quota::GetSendQuota => reports,
        get_send_statistics::GetSendStatistics => reports,
        get_template::GetTemplate => reports,
        list_configuration_sets::ListConfigurationSets => reports,
        list_custom_verification_email_templates::ListCustomVerificationEmailTemplates => reports,
        list_identities::ListIdentities => reports,
        list_identity_policies::ListIdentityPolicies => reports,
        list_receipt_filters::ListReceiptFilters => reports,
        list_receipt_rule_sets::ListReceiptRuleSets => reports,
        list_templates::ListTemplates => reports,
        list_verified_email_addresses::ListVerifiedEmailAddresses => reports,
        put_configuration_set_delivery_options::PutConfigurationSetDeliveryOptions => mutates,
        put_identity_policy::PutIdentityPolicy => mutates,
        reorder_receipt_rule_set::ReorderReceiptRuleSet => mutates,
        send_bounce::SendBounce => mutates,
        send_bulk_templated_email::SendBulkTemplatedEmail => mutates,
        send_custom_verification_email::SendCustomVerificationEmail => mutates,
        send_email::SendEmail => mutates,
        send_raw_email::SendRawEmail => mutates,
        send_templated_email::SendTemplatedEmail => mutates,
        set_active_receipt_rule_set::SetActiveReceiptRuleSet => mutates,
        set_identity_dkim_enabled::SetIdentityDkimEnabled => mutates,
        set_identity_feedback_forwarding_enabled::SetIdentityFeedbackForwardingEnabled => mutates,
        set_identity_headers_in_notifications_enabled::SetIdentityHeadersInNotificationsEnabled => mutates,
        set_identity_mail_from_domain::SetIdentityMailFromDomain => mutates,
        set_identity_notification_topic::SetIdentityNotificationTopic => mutates,
        set_receipt_rule_position::SetReceiptRulePosition => mutates,
        test_render_template::TestRenderTemplate => reports,
        update_account_sending_enabled::UpdateAccountSendingEnabled => mutates,
        update_configuration_set_event_destination::UpdateConfigurationSetEventDestination => mutates,
        update_configuration_set_reputation_metrics_enabled::UpdateConfigurationSetReputationMetricsEnabled => mutates,
        update_configuration_set_sending_enabled::UpdateConfigurationSetSendingEnabled => mutates,
        update_configuration_set_tracking_options::UpdateConfigurationSetTrackingOptions => mutates,
        update_custom_verification_email_template::UpdateCustomVerificationEmailTemplate => mutates,
        update_template::UpdateTemplate => mutates,
        verify_domain_dkim::VerifyDomainDkim => mutates,
        verify_domain_identity::VerifyDomainIdentity => mutates,
        verify_email_address::VerifyEmailAddress => mutates,
        verify_email_identity::VerifyEmailIdentity => mutates,
    );
    // The two operations that STORE a receipt rule, each served in front of the framework's
    // constraint walk: the role a rule's `ConnectAction` is carried out under is read by this
    // service rather than held to the bounds its model declares
    // ([`super::connect_action_role_arn`]). The audited call stays INSIDE the wrapper, so such
    // a call is recorded exactly as every other call of this service is.
    serving_the_connect_role_it_reads!(
        table, engine,
        create_receipt_rule::CreateReceiptRule => mutates,
        update_receipt_rule::UpdateReceiptRule => mutates,
    );
    table.finish()
}
