// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every control-plane call it serves — served and REFUSED
//! alike — is a management event of `payment-cryptography.amazonaws.com`, recorded in the
//! account's event history where CloudTrail's `LookupEvents` reads it, and named by the very
//! id the caller's own response carried.
//!
//! # The two halves of one rule
//!
//! Every response AWS sends names the request it answered, in the response header its
//! protocol reports that id in (`x-amzn-RequestId` for this service's `awsJson1_0`), on a
//! success as much as on a failure; an SDK surfaces it as the call's
//! `ResponseMetadata.RequestId`. The record CloudTrail holds for that same call carries the
//! id as its `requestID`, which is how a client holding a response finds the record of that
//! very call.
//!
//! Neither half is a property of any modelled shape, so no handler can write it: the header
//! belongs to the RESPONSE and the record to the ACCOUNT. Both are therefore owned by the
//! layer every call of this service passes through — the shared wrapper
//! ([`service_common::audited_operation`]), which is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last. This
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the members whose values its records withhold ([`SENSITIVE_MEMBERS`]), and the key
//!   material an export answers, which no record carries either ([`AuditedPaymentCryptography::recorded_answer`]);
//! * which refusals this service decides AHEAD of the request being acted on, whose records
//!   report no parameters because nothing was dispatched with them
//!   ([`AuditedPaymentCryptography::stopped_before_dispatch`]); and
//! * which operations REPORT state and which CHANGE it, which this model states itself
//!   ([`records_read_only`]).
//!
//! The table below is the one this service's front door ROUTES from
//! (`Service::override_operation`), so every request that reaches a modelled operation of
//! this service is served by a path that records it and names its request.
//!
//! Two classes of answer are deliberately NOT event history, both for the shared wrapper's
//! own reason — event history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call this emulator has not implemented, which answers 501 and reached no handler;
//! * a request the front door refuses before any handler runs (a member outside a modelled
//!   constraint), which reached no operation to be dispatched with its parameters. Such a
//!   response still names its request: it is rendered inside this table's outermost layer.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! age (the window a lookup serves) — so a caller looping on any call of this service cannot
//! grow it without end. What one record itself holds is capped there too, and the values a
//! record must not carry at all are [`SENSITIVE_MEMBERS`] below.

use std::sync::Arc;

use serde_json::Value;

use service_common::audited_operation::{
    AuditedRefusal, AuditedService, AuditedTable, CallKind, RecordedAnswer,
};
use service_common::management_events::{
    AuditedResource, ManagementEventLog, RecordedSession, ServedApiCall, HIDDEN_SENSITIVE_VALUE,
};
use smithy_server_runtime::{Operation, OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries.
///
/// Model-derived: this service's shape declares no `cloudTrailEventSource`, and its
/// `awsService.arnNamespace` is `payment-cryptography`
/// (`smithy_query(query="service_info")`), which is the namespace CloudTrail stamps on an
/// event in its `<namespace>.amazonaws.com` form. It is NOT built from the model's
/// `endpointPrefix` (`controlplane.payment-cryptography`), which names the host this
/// endpoint answers on rather than the service a lookup filters an event by: the control
/// plane and the data plane of this service are one event source.
pub const EVENT_SOURCE: &str = "payment-cryptography.amazonaws.com";

/// The members this service's records carry CloudTrail's redaction literal for instead of
/// the value the call carried.
///
/// Each name is one this model marks `@sensitive` at every member it reaches, so a record
/// cannot disclose a value the serving API itself withholds. Read off the model
/// (`smithy_query(query="shape",
/// shape="ImportTr31KeyBlock,ImportTr34KeyBlock,ImportKeyCryptogram,ImportAs2805KeyCryptogram,ImportDiffieHellmanTr31KeyBlock,MpaRequesterComment")`
/// and `smithy_query(query="operation",operation="GetCertificateSigningRequest")`):
///
/// * `WrappedKeyBlock` — the wrapped key material a TR-31, TR-34 or ECDH import carries
///   (`Tr31WrappedKeyBlock` / `Tr34WrappedKeyBlock`, `@sensitive` on both);
/// * `WrappedKeyCryptogram` — the same material in the RSA and AS 2805 cryptogram forms
///   (`WrappedKeyCryptogram`, `@sensitive`);
/// * `RequesterComment` — the comment a requester attaches to an import needing approval
///   (`MpaRequesterComment`, `@sensitive`);
/// * `CertificateSigningRequest` — the signing request a key pair answers
///   (`CertificateSigningRequestType`, `@sensitive`).
///
/// The set is by member NAME, and every member of these names in this model carries the
/// trait, so it holds for whichever operation carries one.
///
/// `KeyMaterial` is deliberately NOT here even though `WrappedKey$KeyMaterial` is
/// `@sensitive`: this model spells a second, non-sensitive member of that name — the import
/// union `ImportKeyInput$KeyMaterial`, which names the wrapping key the import addressed —
/// so a by-name rule would withhold a value the serving API does disclose. The exported
/// material is withheld where it is answered instead
/// ([`AuditedPaymentCryptography::recorded_answer`]).
pub const SENSITIVE_MEMBERS: &[&str] = &[
    "CertificateSigningRequest",
    "RequesterComment",
    "WrappedKeyBlock",
    "WrappedKeyCryptogram",
];

/// The fault shape this service answers a caller whose identity-based policies do not
/// permit the action with, which is the one refusal of this service that AWS decides at the
/// IAM layer ahead of the service reading anything (`crate::service::authorization`).
const ACCESS_DENIED_FAULT_SHAPE: &str = "AccessDeniedException";

/// The `errorCode` a record of such a refusal carries instead.
///
/// It is the AUTHORIZATION layer's own code rather than the code the API answered its caller
/// with: a request refused for want of permission was refused by AWS's own authorization
/// layer — which is why the sentence it carries is that layer's too
/// (`crate::service::authorization`) — and the record of such a call carries that layer's
/// classification. The two are read by different clients: an SDK branches on the code it was
/// answered with, while a detection rule matches on the code in event history, so both are
/// stated, each where it belongs. Every other refusal of this service propagates the fault
/// shape's own name, which is the shared default.
const RECORDED_ACCESS_DENIED_CODE: &str = "AccessDenied";

/// The fault shapes of this model that declare NO member for prose, so a refusal answered
/// with one carried the caller no sentence at all and its record carries no `errorMessage`
/// ([`AuditedPaymentCryptography::recorded_refusal`]).
///
/// MODEL-DERIVED, and the one shape in that position:
/// `smithy_query(query="shape",shape="AccessDeniedException,ConflictException,InternalServerException,PublicPolicyException,ResourceNotFoundException,ServiceQuotaExceededException,ServiceUnavailableException,ThrottlingException,ValidationException")`
/// reports a `Message` member on every error shape of this model but
/// `ResourceNotFoundException`, whose one member (`ResourceId`) names the subject that could
/// not be located instead.
const FAULT_SHAPES_WITHOUT_PROSE: &[&str] = &["ResourceNotFoundException"];

/// The CloudFormation type name a record names one of this service's KEYS by, in an event's
/// `Resources`: this service's own `awsService.cloudFormationName`
/// (`smithy_query(query="service_info")` -> `PaymentCryptography`) and the key resource the
/// model declares (`KeyResource`), in the `AWS::<name>::<Resource>` form CloudTrail reports a
/// resource's type in.
const KEY_RESOURCE_TYPE: &str = "AWS::PaymentCryptography::Key";

/// How many keys one record names, which bounds what a caller can make one record hold: an
/// import names at most a handful of keys (its wrapping key, its certificate authority, the
/// private half of an agreement), so a document carrying more than this names them in its
/// parameters and the record's resource list stops here.
const MAX_NAMED_RESOURCES: usize = 8;

/// The member of an `ExportKey` answer that carries the key material the export wrapped,
/// as the record's own document names it — `WrappedKey$KeyMaterial`, which this model marks
/// `@sensitive` (`smithy_query(query="shape",shape="WrappedKey")`).
const EXPORTED_KEY_MATERIAL_POINTER: &str = "/wrappedKey/keyMaterial";

/// Whether the record of a call to `operation` reports it as having only REPORTED state.
///
/// MODEL-DERIVED: an operation's `@readonly` trait is the one statement of this, and it is
/// not the same as the operation's name reading like a read — `GetParametersForImport` hands
/// out an import token this service then holds, and `GetCertificateSigningRequest` and
/// `GetDefaultKeyReplicationRegions` carry no such trait either. Source:
/// `smithy_query(query="operation", operation=…)` reports `readonly: true` for exactly these
/// eight operations of this model and for no other.
pub(crate) fn records_read_only(operation: &str) -> bool {
    matches!(
        operation,
        "GetAlias"
            | "GetKey"
            | "GetMpaTeamAssociation"
            | "GetPublicKeyCertificate"
            | "GetResourcePolicy"
            | "ListAliases"
            | "ListKeys"
            | "ListTagsForResource"
    )
}

/// The kind of call the shared table serves one operation as, from the model's own trait.
fn call_kind(operation: &str) -> CallKind {
    if records_read_only(operation) {
        CallKind::Reporting
    } else {
        CallKind::Mutating
    }
}

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct AuditedPaymentCryptography<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> AuditedPaymentCryptography<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading (`service_common::on_behalf_of_calls::management_event_log`), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }

    /// The keys the call whose recorded parameters are `parameters` addressed, each as the
    /// pair an event's `Resources` names a key by.
    ///
    /// A key ARN is named AS THE REQUEST CARRIED IT, whether or not this account holds that
    /// key: the resources an event names are what the call addressed, which is exactly what a
    /// reader auditing a refused call needs — a lookup by that name finds the call that named
    /// it. An ALIAS is named by the key ARN it resolves to, the one identifier a key is joined
    /// to its record by, and names nothing when it resolves to no key, since there is no key
    /// to name.
    fn addressed_keys(&self, parameters: &Value) -> Vec<AuditedResource> {
        let mut identifiers: Vec<String> = Vec::new();
        addressed_identifiers(parameters, &mut identifiers);
        // The store is read with no guard of this service held by the caller — the handler
        // that served the call returned before the record was built — and nothing here writes
        // to it.
        let keys = crate::state::service_state(&*self.engine);
        let mut named: Vec<AuditedResource> = Vec::new();
        for identifier in identifiers {
            let arn = if crate::state::alias_name_from_identifier(&identifier).is_some() {
                match keys
                    .as_ref()
                    .and_then(|keys| keys.lock().resolve_key_arn(&identifier))
                {
                    Some(arn) => arn,
                    None => continue,
                }
            } else {
                identifier
            };
            let entry = AuditedResource::new(KEY_RESOURCE_TYPE, arn);
            if !named.contains(&entry) {
                named.push(entry);
            }
        }
        named
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for AuditedPaymentCryptography<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by
            // definition, so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        let mut call = call;
        // A refusal of this service that carried the caller NO sentence — its fault shape
        // declares no member for prose ([`Self::recorded_refusal`]) — is recorded with its
        // code and no `errorMessage` at all, rather than with an empty one: the presence of
        // the member is what tells a reader of event history that the API said something
        // about the failure, so a key carrying nothing would say the opposite of what
        // happened.
        if call.error_message.as_deref().is_some_and(str::is_empty) {
            call.error_message = None;
        }
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's. The
        // guard is BOUND rather than used as a temporary: a local is released before the
        // handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, crate::state::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a key and an alias are one account's in one Region, so a
        // record belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is answered below: a record of a call of this service names the KEYS that
    // call acted on, which is what a lookup by `ResourceName` filters on.

    fn resources(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        region: &str,
    ) -> Vec<AuditedResource> {
        // The keys the call addressed, each by the ARN a reader joins the record to the key
        // by. Neither the operation nor the Region is read: which value names a key is the
        // VALUE's own fact in this model — every key identifier it declares is a `KeyArn` or
        // a `KeyArnOrKeyAliasType`, whose forms are an ARN of this service's `key/` resource
        // and an alias naming one — so a member added to the model names the key it carries
        // without this table being edited.
        let _ = (operation, region);
        self.addressed_keys(request_parameters)
    }

    fn recorded_refusal(&self, refusal: AuditedRefusal<'_>) -> (String, String) {
        // One classification for the whole service, whichever layer worded the refusal: a
        // call refused for want of permission is recorded under the authorization layer's
        // own code ([`RECORDED_ACCESS_DENIED_CODE`]), and every other refusal under the
        // fault shape the caller was answered with.
        let code = if refusal.error_code == ACCESS_DENIED_FAULT_SHAPE {
            RECORDED_ACCESS_DENIED_CODE
        } else {
            refusal.error_code
        };
        // The sentence is the caller's own — and NOTHING for a refusal that carried the
        // caller no sentence at all. A fault shape of this model that declares no member for
        // prose ([`FAULT_SHAPES_WITHOUT_PROSE`]) renders its own NAME as its text, which is
        // the code the record already carries and not something the API said: recorded as no
        // message, which [`Self::record`] then leaves out of the record altogether.
        let message = if FAULT_SHAPES_WITHOUT_PROSE.contains(&refusal.error_code) {
            ""
        } else {
            refusal.error_message
        };
        (code.to_string(), message.to_string())
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_answer(&self, answer: RecordedAnswer<'_>) -> Option<serde_json::Value> {
        // What a call ANSWERED, with the one answered value this service withholds replaced
        // by the redaction literal: the key material an export wrapped, which this model
        // marks `@sensitive` and which a record must no more carry than it carries the
        // wrapped block an import sent. Every other member of every answer is recorded as the
        // call answered it.
        let mut answered = answer.answered?;
        if let Some(material) = answered.pointer_mut(EXPORTED_KEY_MATERIAL_POINTER) {
            *material = serde_json::Value::String(HIDDEN_SENSITIVE_VALUE.to_string());
        }
        Some(answered)
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn stopped_before_dispatch(
        &self,
        operation: &str,
        shape_name: &str,
        http_status: u16,
    ) -> bool {
        // The ONE refusal of this service that is decided before the request is acted on:
        // whether the caller may perform the action at all is the IAM layer's verdict, taken
        // ahead of the service reading or writing anything
        // (`crate::service::authorization`), so a call refused for want of permission was
        // never dispatched and its record reports no parameters. Every other refusal of this
        // service — a key that is not there, a name already taken, material that is not
        // intact — is one the operation itself reached, so its record carries what it was
        // dispatched with.
        let _ = (operation, http_status);
        shape_name == ACCESS_DENIED_FAULT_SHAPE
    }
}

/// Every key identifier the recorded document `value` carries, in document order and without
/// repetition.
///
/// VALUE-shaped rather than member-shaped: every identifier of a key this model declares is a
/// `KeyArn` (`^arn:aws:payment-cryptography:…:key/[0-9a-zA-Z]{16,64}$`) or a
/// `KeyArnOrKeyAliasType` (that ARN, an alias ARN, or a bare `alias/<name>`), so what names a
/// key is the value's own form and not which member carries it — which is what lets one
/// reading answer for every operation, the mechanisms of an import's key-material union
/// included.
///
/// The walk is over a document the recorder has already bounded by depth and by value count,
/// and stops at [`MAX_NAMED_RESOURCES`] names.
fn addressed_identifiers(value: &Value, found: &mut Vec<String>) {
    if found.len() >= MAX_NAMED_RESOURCES {
        return;
    }
    match value {
        Value::String(text) => {
            if names_a_key(text) && !found.iter().any(|held| held == text) {
                found.push(text.clone());
            }
        }
        Value::Array(items) => {
            for item in items {
                addressed_identifiers(item, found);
            }
        }
        Value::Object(members) => {
            for member in members.values() {
                addressed_identifiers(member, found);
            }
        }
        _ => {}
    }
}

/// Whether `value` is an identifier of a key of THIS service: an ARN of its `key/` resource,
/// or an alias naming one (`crate::state::alias_name_from_identifier`, which admits both
/// forms the modelled `KeyArnOrKeyAliasType` gives an alias).
fn names_a_key(value: &str) -> bool {
    if crate::state::alias_name_from_identifier(value).is_some() {
        return true;
    }
    ::service_common::arn::parse(value).is_some_and(|arn| {
        arn.vendor == crate::state::ARN_SERVICE
            && arn
                .resource
                .starts_with(crate::state::KEY_ARN_RESOURCE_PREFIX)
    })
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsJson1_0` (`smithy_query(query="service_info")` reports the one protocol
/// `awsJson1_0`), whose errors carry the fault shape in the body's `__type` rather than in a
/// header — the same value the generated per-operation shim passes, so a refusal raised ahead
/// of a handler reads exactly as it did before.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.0",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// Serve one operation of this service AUDITED, as a call of the kind the model's own
/// `@readonly` trait makes it, with the audited call INSIDE this service's own front door
/// ([`super::StatedPerOperation`]) — so a record still reports the operation's own input and
/// outcome, whatever that front door does to the rendered answer.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(<crate::ops::$module::$operation<Eng> as Operation>::NAME),
                |audited, _envelope| super::StatedPerOperation::new(audited),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the 32 operations `smithy_query(query="list_operations")` lists — the
/// ones this emulator has not implemented included: a stub answers 501 and the wrapper
/// records nothing for it, so an operation implemented later is auditable the moment it
/// serves a call rather than when someone remembers to add it. The table is what this
/// service's front door routes from, so a key missing from it would be a request this
/// service could no longer serve at all; `crate::service`'s own test reads the operation
/// names off the MODEL and fails when one is missing.
pub(crate) fn audited_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let recorder = Arc::new(AuditedPaymentCryptography::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        add_key_replication_regions::AddKeyReplicationRegions,
        associate_mpa_team::AssociateMpaTeam,
        create_alias::CreateAlias,
        create_key::CreateKey,
        delete_alias::DeleteAlias,
        delete_key::DeleteKey,
        delete_resource_policy::DeleteResourcePolicy,
        disable_default_key_replication_regions::DisableDefaultKeyReplicationRegions,
        disassociate_mpa_team::DisassociateMpaTeam,
        enable_default_key_replication_regions::EnableDefaultKeyReplicationRegions,
        export_key::ExportKey,
        get_alias::GetAlias,
        get_certificate_signing_request::GetCertificateSigningRequest,
        get_default_key_replication_regions::GetDefaultKeyReplicationRegions,
        get_key::GetKey,
        get_mpa_team_association::GetMpaTeamAssociation,
        get_parameters_for_export::GetParametersForExport,
        get_parameters_for_import::GetParametersForImport,
        get_public_key_certificate::GetPublicKeyCertificate,
        get_resource_policy::GetResourcePolicy,
        import_key::ImportKey,
        list_aliases::ListAliases,
        list_keys::ListKeys,
        list_tags_for_resource::ListTagsForResource,
        put_resource_policy::PutResourcePolicy,
        remove_key_replication_regions::RemoveKeyReplicationRegions,
        restore_key::RestoreKey,
        start_key_usage::StartKeyUsage,
        stop_key_usage::StopKeyUsage,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_alias::UpdateAlias,
    );
    table.finish()
}

#[cfg(test)]
#[path = "management_events/tests.rs"]
mod model_held_statements;

#[cfg(test)]
mod tests {
    //! The two halves of this module's rule, over this service's own wire.

    use serde_json::{json, Value};

    use crate::service::test_support::{Emulator, AMBIENT_KEY, REGION};

    /// A `KeyArn`-shaped identifier of the form the model admits that names no key this
    /// store ever minted, for the rows that address a key the account does not hold.
    fn absent_key_arn() -> String {
        format!(
            "arn:aws:payment-cryptography:{REGION}:{}:key/neverminted00000",
            ::engine::emulator_account_id()
        )
    }

    /// One row: a call this service serves, and what the record of it must carry.
    struct Row {
        case: &'static str,
        /// The operation the call names, which is the record's `eventName`.
        operation: &'static str,
        body: Value,
        /// The status the caller is answered with.
        status: u16,
        /// Whether the operation only REPORTS state — the record's `readOnly`.
        read_only: bool,
        /// The error code the record must carry, and `None` for a call that was served.
        error_code: Option<&'static str>,
        /// Whether the record carries what the call answered: a mutating call that
        /// succeeded does, and a read or a refused call does not.
        answered: bool,
    }

    /// RULE, over both read/write kinds, both outcomes a dispatched call has and five
    /// operations: a control-plane call of this service is answered under a request id its
    /// response names, and is recorded as a management event of this service's event source
    /// carrying that same id.
    #[tokio::test]
    async fn every_served_call_names_its_request_and_is_recorded_under_that_id() {
        let emulator = Emulator::new();
        let key_arn = emulator.minted_key().await;
        let absent = absent_key_arn();

        let rows = vec![
            Row {
                case: "an alias created for a key the account holds",
                operation: "CreateAlias",
                body: json!({"AliasName": "alias/audited-1", "KeyArn": key_arn}),
                status: 200,
                read_only: false,
                error_code: None,
                answered: true,
            },
            Row {
                case: "that alias read back",
                operation: "GetAlias",
                body: json!({"AliasName": "alias/audited-1"}),
                status: 200,
                read_only: true,
                error_code: None,
                answered: false,
            },
            Row {
                case: "an alias created for a key the account does not hold",
                operation: "CreateAlias",
                body: json!({"AliasName": "alias/audited-2", "KeyArn": absent}),
                status: 400,
                read_only: false,
                error_code: Some("ResourceNotFoundException"),
                answered: false,
            },
            Row {
                case: "the aliases listed",
                operation: "ListAliases",
                body: json!({}),
                status: 200,
                read_only: true,
                error_code: None,
                answered: false,
            },
            Row {
                case: "that alias deleted",
                operation: "DeleteAlias",
                body: json!({"AliasName": "alias/audited-1"}),
                status: 200,
                read_only: false,
                // `DeleteAlias` answers an output with no member at all, so there is
                // nothing for a record to report as what the call answered.
                answered: false,
                error_code: None,
            },
            Row {
                case: "an alias deleted twice",
                operation: "DeleteAlias",
                body: json!({"AliasName": "alias/audited-1"}),
                status: 400,
                read_only: false,
                error_code: Some("ResourceNotFoundException"),
                answered: false,
            },
        ];

        let mut named: Vec<String> = Vec::new();
        for row in &rows {
            let answered = emulator
                .call(AMBIENT_KEY, row.operation, row.body.clone())
                .await;
            assert_eq!(
                answered.status, row.status,
                "case {:?}: expected status {}, got {} with {}",
                row.case, row.status, answered.status, answered.body
            );
            let request_id = answered.request_id.clone().unwrap_or_default();
            assert!(
                !request_id.is_empty(),
                "case {:?}: every response names the request it answers in the header this \
                 protocol reports it in, got {:?}",
                row.case,
                answered.body
            );
            named.push(request_id.clone());

            let record = emulator.record_of(row.case, &request_id);
            assert_eq!(
                (
                    record.get("eventName"),
                    record.get("eventSource"),
                    record.get("eventCategory"),
                    record.get("readOnly"),
                    record.get("awsRegion"),
                    record.get("recipientAccountId"),
                ),
                (
                    Some(&json!(row.operation)),
                    Some(&json!(super::EVENT_SOURCE)),
                    Some(&json!("Management")),
                    Some(&json!(row.read_only)),
                    Some(&json!(REGION)),
                    Some(&json!(::engine::emulator_account_id())),
                ),
                "case {:?}: expected the call's own record, got {record}",
                row.case
            );
            assert_eq!(
                record.get("errorCode"),
                row.error_code.map(|code| json!(code)).as_ref(),
                "case {:?}: expected error code {:?}, got {record}",
                row.case,
                row.error_code
            );
            let elements = record.get("responseElements");
            if row.answered {
                assert_ne!(
                    elements,
                    Some(&Value::Null),
                    "case {:?}: a mutating call that succeeded records what it answered, got \
                     {record}",
                    row.case
                );
            } else {
                assert_eq!(
                    elements,
                    Some(&Value::Null),
                    "case {:?}: a read, and a call that failed, record no response elements, \
                     got {record}",
                    row.case
                );
            }
        }

        // Each call is answered under an id of its own, which is what the per-row lookup
        // above rests on: two calls to one operation are two records, told apart by that id.
        let mut distinct = named.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            named.len(),
            "expected one id per call, got {named:?}"
        );
    }

    /// RULE: a record carries no value of a member this model declares `@sensitive`, so the
    /// wrapped material an import sent appears nowhere in event history — while the rest of
    /// the parameters, the wrapping key the import addressed among them, are recorded as the
    /// call carried them.
    #[tokio::test]
    async fn an_imports_record_withholds_the_wrapped_material_it_carried() {
        let emulator = Emulator::new();
        // The wrapped block itself: a value no stored key can unwrap, so the import is
        // refused — which is the path a record of a REFUSED call is read off, and the one
        // the material must not reach either.
        let wrapped = format!("D0144D0AB00E0000{}", "FEDCBA9876543210".repeat(8));
        let answered = emulator
            .call(
                AMBIENT_KEY,
                "ImportKey",
                json!({
                    "KeyMaterial": {
                        "Tr31KeyBlock": {
                            "WrappingKeyIdentifier": absent_key_arn(),
                            "WrappedKeyBlock": wrapped,
                        }
                    }
                }),
            )
            .await;
        let request_id = answered.request_id.clone().unwrap_or_default();
        let record = emulator.record_of("an import refused", &request_id);
        assert!(
            !record.to_string().contains(&wrapped),
            "case \"an import refused\": the wrapped block must not reach the record, got \
             {record}"
        );
        // The one member the key-material union carried, whichever name the record's
        // document spells that union's variant under.
        let material = record
            .pointer("/requestParameters/keyMaterial")
            .and_then(Value::as_object)
            .and_then(|union| union.values().next())
            .unwrap_or_else(|| {
                panic!("case \"an import refused\": expected the key material in {record}")
            });
        assert_eq!(
            (
                material.get("wrappedKeyBlock"),
                material.get("wrappingKeyIdentifier"),
            ),
            (
                Some(&json!(::service_common::management_events::HIDDEN_SENSITIVE_VALUE)),
                Some(&json!(absent_key_arn())),
            ),
            "case \"an import refused\": the wrapped block is recorded under the redaction \
             literal and the wrapping key the import addressed as the call carried it, got \
             {record}"
        );
    }

    /// RULE: the `errorMessage` of a record is the sentence the CALLER was answered with, so a
    /// refusal whose fault shape declares no member for prose — the not-found refusal, whose
    /// one member names the subject — is recorded with its code and no `errorMessage` at all,
    /// while a refusal that does carry prose records that very sentence.
    #[tokio::test]
    async fn a_record_carries_the_sentence_the_caller_read_and_no_key_when_there_was_none() {
        let emulator = Emulator::new();
        let key_arn = emulator.minted_key().await;
        // A refusal carrying no prose: the create names a key the account does not hold.
        let absent = emulator
            .call(
                AMBIENT_KEY,
                "CreateAlias",
                json!({"AliasName": "alias/message-1", "KeyArn": absent_key_arn()}),
            )
            .await;
        let record = emulator.record_of(
            "a create for a key the account does not hold",
            &absent.request_id.clone().unwrap_or_default(),
        );
        assert_eq!(
            (record.get("errorCode"), record.get("errorMessage")),
            (Some(&json!("ResourceNotFoundException")), None),
            "case \"a create for a key the account does not hold\": a refusal carrying no \
             prose is recorded with its code alone, got {record}"
        );

        // A refusal that DOES carry prose: the name is already registered.
        let taken = "alias/message-2";
        let created = emulator
            .call(
                AMBIENT_KEY,
                "CreateAlias",
                json!({"AliasName": taken, "KeyArn": key_arn}),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup: the first create must be served, got {}",
            created.body
        );
        let conflict = emulator
            .call(
                AMBIENT_KEY,
                "CreateAlias",
                json!({"AliasName": taken, "KeyArn": key_arn}),
            )
            .await;
        assert!(
            !conflict.message().is_empty(),
            "case \"a create of a name the account already holds\": this refusal carries \
             prose, got {:?}",
            conflict.body
        );
        let record = emulator.record_of(
            "a create of a name the account already holds",
            &conflict.request_id.clone().unwrap_or_default(),
        );
        assert_eq!(
            (
                record.get("errorCode"),
                record.get("errorMessage").and_then(Value::as_str),
            ),
            (
                Some(&json!("ConflictException")),
                Some(conflict.message().as_str()),
            ),
            "case \"a create of a name the account already holds\": the record carries the \
             caller's own sentence, got {record}"
        );
    }

    /// RULE: a record names the KEYS the call acted on in its `Resources`, each by the ARN a
    /// reader joins the record to the key by — a key ARN as the request carried it, whether or
    /// not the account holds that key, and an alias by the key it resolves to.
    #[tokio::test]
    async fn a_record_names_the_keys_the_call_addressed() {
        let emulator = Emulator::new();
        let key_arn = emulator.minted_key().await;
        let alias = "alias/named-resource";
        let created = emulator
            .call(
                AMBIENT_KEY,
                "CreateAlias",
                json!({"AliasName": alias, "KeyArn": key_arn}),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup: the alias create must be served, got {}",
            created.body
        );

        // (case, the identifier the call addressed the key by, the ARN the record names)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "a key read by its own ARN",
                key_arn.clone(),
                Some(key_arn.clone()),
            ),
            (
                "the same key read through the alias bound to it",
                alias.to_string(),
                Some(key_arn.clone()),
            ),
            (
                "a key ARN the account does not hold",
                absent_key_arn(),
                Some(absent_key_arn()),
            ),
            (
                "an alias the registry does not hold",
                "alias/named-resource-absent".to_string(),
                None,
            ),
        ];
        for (case, identifier, expected) in &rows {
            let answered = emulator
                .call(AMBIENT_KEY, "GetKey", json!({"KeyIdentifier": identifier}))
                .await;
            let record =
                emulator.record_of(case, &answered.request_id.clone().unwrap_or_default());
            let named: Vec<Value> = record
                .get("resources")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let expected: Vec<Value> = expected
                .iter()
                .map(|arn| {
                    json!({
                        "accountId": ::engine::emulator_account_id(),
                        "type": "AWS::PaymentCryptography::Key",
                        "ARN": arn,
                    })
                })
                .collect();
            assert_eq!(
                named, expected,
                "case {case:?}: expected the record to name {expected:?}, got {record}"
            );
        }
    }
}
