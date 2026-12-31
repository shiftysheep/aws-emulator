// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER MANAGED KMS key an elastic cluster is encrypted with: resolving the
//! identifier a request names it by, judging whether KMS would encrypt under it, and the
//! authorization this service holds on it.
//!
//! # The rule this module implements
//!
//! `kmsKeyId` is "the KMS key identifier to use to encrypt the new elastic cluster … If you
//! are creating a cluster using the same Amazon account that owns this KMS encryption key,
//! you can use the KMS key alias instead of the ARN"
//! (`smithy_query(query="doc",shape="CreateClusterInput",member="kmsKeyId")`), so the value a
//! request carries is a REFERENCE in any of the forms a key identifier takes, and the key
//! behind it is KMS's to resolve. Three things follow, and this module is where all three
//! are decided:
//!
//! 1. The cluster records the KEY, not the reference: what the resource reports is the ARN
//!    `kms:DescribeKey` resolves the identifier to (`KeyMetadata$Arn`), so an alias is an
//!    input form only and repointing it cannot change which key a stored cluster names.
//! 2. A reference KMS will not encrypt under is refused BEFORE the cluster is minted, in the
//!    operation's own `ValidationException`: a cluster whose storage could never be encrypted
//!    is not a cluster, so the failure belongs at the API rather than at run time. Which
//!    references those are is KMS's answer and not this service's guess — an identifier KMS
//!    resolves no key for, a key whose `KeyState` admits no cryptographic use, and a key no
//!    data key can be generated under (an asymmetric one), each reported with KMS's own
//!    sentence ([`relayed`], [`unusable_state_message`]).
//! 3. Encrypting under a key the ACCOUNT owns is something this service does on the account's
//!    behalf, and it may do so only with an authorization KMS itself holds: creating such a
//!    cluster takes a GRANT on the resolved key for the service principal this service calls
//!    KMS as ([`service_principal`]), permitting the key operations an encrypted cluster needs
//!    ([`GRANT_OPERATIONS`]) and retirable by that same principal — and deleting the cluster
//!    RETIRES it ([`retire`]), because an authorization outlives nothing it was taken for.
//!    `kms:ListGrants` on the key is then the record of what this service may do with it,
//!    which is what a key owner audits and revokes against.
//!
//! Only a key the request NAMES is resolved and granted on: a cluster created with no
//! `kmsKeyId` uses "the default encryption key that KMS creates for your account"
//! (the same member's documentation), which is not the account's key to authorize on.
//!
//! # How KMS is reached
//!
//! The way every emulated service reaches another: the AWS SDK driven over the framework's
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]), through the
//! tree's one construction of that client and its one reading of a key identifier
//! (`service_common::kms_key::endpoint_holding`, which resolves a key named by an ARN at the
//! endpoint that ARN names). No socket is opened, no name is resolved, nothing outside this
//! process is reachable, and the credentials are the emulator's own — the caller's
//! `Authorization` header is never forwarded. Every call is made with NO store lock held.
//!
//! # What an answer from KMS establishes
//!
//! A DEFINITE negative — KMS answering, with a client status, about the key itself — is a
//! refusal, carried as the answer KMS gave ([`relayed`]), and nothing is created. Anything
//! else establishes nothing about the key: an emulator assembled with no KMS beside this
//! service (the front door's own refusal, `service_common::in_process_refusal`), a fault, a
//! refusal of the call itself. Such an answer refuses nothing and takes no grant — the
//! cluster is created with the reference the request carried — and it is logged, because a
//! deployment with no KMS to ask is one where this half of the contract does not run.
//!
//! # What the account's event history says about these calls
//!
//! None of these calls is one a client made: the client called this service, and the KMS call
//! its cluster needed was made by this service FOR that client. CloudTrail records such a call
//! as a call of the service that was CALLED — `eventSource` `kms.amazonaws.com`, `eventName`
//! the KMS operation — with the CALLER's own `userIdentity` and `invokedBy` naming this
//! service ([`AUDITED_AS`]), which is how a key owner tells a call this service made for a
//! client from one the client made itself. The one builder of such a record is shared
//! ([`::service_common::on_behalf_of_calls`]). Recording is best effort, like every recorder
//! in this tree: an engine with no event history records nothing and the call it was made for
//! is served exactly as it would be otherwise.

use std::time::SystemTime;

use ::aws_sdk_kms::error::ProvideErrorMetadata;
use ::aws_smithy_runtime_api::client::orchestrator::HttpResponse;
use ::service_common::on_behalf_of_calls::{record_on_behalf_of, OnBehalfOfCall};
use ::service_common::management_events::AuditedResource;
use ::service_common::relayed_refusal::{answered_request_id, caught_exception_message, CaughtCall};

/// The KMS operations the grant an encrypted cluster holds on its key permits, as
/// `GrantOperation` names them
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
///
/// What encrypting an elastic cluster's storage under the key needs: a data key to encrypt
/// the volume with — asked for both with and without its plaintext — the decrypt that reads
/// it back, the read that resolves the key, and the `CreateGrant` that lets the service hand
/// the same authorization to the components it fans the cluster's shards out over.
pub const GRANT_OPERATIONS: [&str; 5] = [
    "CreateGrant",
    "Decrypt",
    "DescribeKey",
    "GenerateDataKey",
    "GenerateDataKeyWithoutPlaintext",
];

/// How many grants ONE cluster takes on the key it is encrypted with.
pub const GRANTS_PER_CLUSTER: usize = 1;

/// The `eventSource` of the service these calls are made TO, in CloudTrail's
/// `<endpoint-prefix>.amazonaws.com` form.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";

/// The service that MADE these calls, as the record's `userIdentity.invokedBy` names it: this
/// service's own `eventSource`, which is the GLOBAL form — `invokedBy` names the service, and
/// the regional spelling belongs to the grantee principal the grant itself carries
/// ([`service_principal`]).
pub const AUDITED_AS: &str = "docdb-elastic.amazonaws.com";

/// The service name a relayed KMS answer names itself by, which is KMS's own.
const KMS_SERVICE_NAME: &str = "AWSKMS";

/// How the rendering of a caught exception states a field there was no answer to read it
/// from.
const NO_ANSWER: &str = "null";

/// The error code KMS answers an authorization failure under, which is the one answer about
/// the key that is about this service's PERMISSION on it rather than about the key itself.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The KMS operation that resolves the key, as KMS's model names it.
const DESCRIBE_KEY_OPERATION: &str = "DescribeKey";

/// The KMS operation that mints the data key the cluster's storage is encrypted with.
const GENERATE_DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The KMS operation that opens that data key again, which is what reading the storage back
/// needs.
const DECRYPT_OPERATION: &str = "Decrypt";

/// The KMS operation that takes the grant, as KMS's model names it.
const CREATE_GRANT_OPERATION: &str = "CreateGrant";

/// The KMS operation that retires it again.
const RETIRE_GRANT_OPERATION: &str = "RetireGrant";

/// The `DataKeySpec` the cluster's storage data key is generated under: the AES-256 key a
/// service encrypting data at rest wraps its volume with.
const DATA_KEY_SPEC: &str = "AES_256";

/// How CloudTrail names a KMS key in the `Resources` of an event about one, which is the
/// resource type a lookup by resource selects such an event on.
const KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// The service principal this service calls KMS as, for `region`.
///
/// The REGIONAL form, because the grant is taken at one Region's endpoint on a key that lives
/// in that Region: an AWS service principal is `<service>.<region>.amazonaws.com` where the
/// service's use of the key is regional, and this service's namespace is the one its own
/// endpoint and ARNs carry (`docdb-elastic`).
#[must_use]
pub fn service_principal(region: &str) -> String {
    format!("docdb-elastic.{region}.amazonaws.com")
}

/// One grant a cluster holds on the customer managed key its storage is encrypted under.
///
/// Both members are what KMS answered: the key's own ARN as `kms:DescribeKey` reports it
/// (`KeyMetadata$Arn`) and the `GrantId` `kms:CreateGrant` minted. They are kept together
/// because retiring the grant names both — "to identify the grant to retire, use a grant
/// token, or both the grant ID and a key identifier of the KMS key" — and a grant token is a
/// credential, so none is stored.
#[derive(Debug, Clone)]
pub struct KeyGrant {
    /// The ARN of the key the grant is on, as KMS reports the key.
    pub key_arn: String,
    /// The `GrantId` KMS minted for the grant.
    pub grant_id: String,
}

/// Why the key a request named cannot encrypt the resource it was named for — as KMS
/// answered it, and in the class the asking operation reports it under.
#[derive(Debug, Clone)]
pub enum Refusal {
    /// The key itself is unusable: KMS resolves no key for the identifier, the key's state
    /// admits no cryptographic use, or no data key can be generated under it. The operation's
    /// own `ValidationException`, because the REQUEST named a key it cannot be served with.
    Unusable(String),
    /// KMS withheld from this service the authorization the cluster needs on the key. The
    /// operation's own `AccessDeniedException`, because nothing about the request is invalid
    /// — the key's own policy refused.
    Unauthorized(String),
}

impl Refusal {
    /// The sentence this refusal carries, which is the answer KMS gave.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Unusable(message) | Self::Unauthorized(message) => message,
        }
    }
}

/// What came of admitting the key a request named.
#[derive(Debug, Clone)]
pub enum Admission {
    /// KMS resolved the key, would encrypt under it, and holds these grants for the resource.
    Admitted {
        /// The key's own ARN, which is what the resource records as its `kmsKeyId`.
        key_arn: String,
        /// The grants KMS holds for the resource on that key.
        grants: Vec<KeyGrant>,
    },
    /// KMS answered about the key, with a client status, and nothing is created.
    Refused(Refusal),
    /// KMS established nothing about the key (see the module docs), so nothing is refused and
    /// no grant is held: the resource records the reference the request carried.
    Unknown,
}

/// Admit the key `identifier` names for the resource being created, at the endpoint holding
/// it, taking `grants_wanted` grants on it for this service's principal in `region`.
///
/// The key is RESOLVED first (`kms:DescribeKey`, the read that "provides detailed information
/// about a KMS key"): the resource records the key's own ARN and a grant names the key it was
/// taken on by that ARN, while the request may name the key by an alias, an alias ARN or a key
/// id instead. Then the three judgements the module docs state, in the order a create meets
/// them: the key's state, whether a data key can be generated under it, and the authorization
/// this service needs on it. A refusal at any of them leaves nothing behind — any grant
/// already taken is retired again rather than left on a key for a resource that is not
/// created.
///
/// `grants_wanted` is 0 for a resource that needs the key RESOLVED and judged but holds no
/// authorization of its own on it.
pub async fn admit<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
    grants_wanted: usize,
) -> Admission {
    let Some(client) = ::service_common::kms_key::endpoint_holding(ctx, region, identifier) else {
        return Admission::Unknown;
    };
    let described = match client.describe_key().key_id(identifier).send().await {
        Ok(described) => described,
        Err(error) => return answered_about_the_key(&error, "resolve", identifier),
    };
    let metadata = described.key_metadata();
    let Some(key_arn) = metadata
        .and_then(::aws_sdk_kms::types::KeyMetadata::arn)
        .filter(|arn| !arn.is_empty())
        .map(str::to_string)
    else {
        // KMS answered about the key but did not say WHICH key it is, so there is nothing to
        // record as the resource's key and nothing to take a grant on by the key's own
        // identifier.
        ::tracing::warn!(
            kms_key = ?identifier,
            "KMS reported no ARN for the key this request names, so the reference is kept as given"
        );
        return Admission::Unknown;
    };
    // The read that resolved the key is a call this service made for the caller, so the
    // account's event history carries it as one: the selector it carried is the one the
    // request named, the resource it acted on is the key that selector RESOLVED to, and a read
    // answers no `responseElements`.
    record(
        engine,
        ctx,
        region,
        MadeCall {
            operation: DESCRIBE_KEY_OPERATION,
            read_only: A_READ_OF_THE_KEY,
            on_key: &key_arn,
            request_parameters: ::serde_json::json!({"keyId": identifier}),
            response_elements: None,
        },
    );

    // "The KMS key that you use for this operation must be in a compatible key state": a key
    // whose state admits no cryptographic use cannot encrypt the resource, and that is this
    // service's OWN judgement of the metadata it just read rather than an answer to a call, so
    // the rendering states no call behind it ([`unusable_state_message`]). Grounded in what
    // KMS ANSWERED: a state it reported none of, and one this emulator does not know, decide
    // nothing.
    if let Some(key_state) = metadata
        .and_then(::aws_sdk_kms::types::KeyMetadata::key_state)
        .map(::aws_sdk_kms::types::KeyState::as_str)
        .filter(|state| ::service_common::kms_key::STATES_THAT_ADMIT_NO_USE.contains(state))
    {
        return Admission::Refused(Refusal::Unusable(unusable_state_message(key_state)));
    }

    // The DATA KEY the resource's storage is encrypted with, asked for under the key the
    // request named, and then OPENED again — the two halves of envelope encryption: a service
    // that encrypts storage under a customer managed key asks the key for a data key and
    // decrypts that data key to read the storage back, so both calls are made and both are
    // what the grant below permits. Generating it is also the call that decides whether the
    // key is one this service can encrypt under at all — "you must use a symmetric encryption
    // KMS key to encrypt data keys. You cannot use an asymmetric KMS key" — so the answer a
    // caller is given about such a key is KMS's own, from the call that was actually made
    // rather than from a sentence this service worded about a call it never attempted. No key
    // material is retained: this emulator's storage is this process's memory.
    let sealed = client
        .generate_data_key()
        .key_id(&key_arn)
        .key_spec(::aws_sdk_kms::types::DataKeySpec::from(DATA_KEY_SPEC))
        .send()
        .await;
    let sealed = match sealed {
        Ok(sealed) => sealed,
        Err(error) => return answered_about_the_key(&error, "generate a data key under", &key_arn),
    };
    record(
        engine,
        ctx,
        region,
        MadeCall {
            operation: GENERATE_DATA_KEY_OPERATION,
            read_only: A_USE_OF_THE_KEY,
            on_key: &key_arn,
            request_parameters: ::serde_json::json!({
                "keyId": key_arn,
                "keySpec": DATA_KEY_SPEC,
            }),
            // What that call answers with is the data key, in both its forms: key material,
            // which no record carries.
            response_elements: None,
        },
    );
    if let Some(ciphertext) = sealed.ciphertext_blob {
        // Opening the sealed data key again is what reading the storage back needs, so it is
        // asked for now rather than being assumed to work later.
        if let Err(error) = client
            .decrypt()
            .ciphertext_blob(ciphertext)
            .key_id(&key_arn)
            .send()
            .await
        {
            return answered_about_the_key(&error, "open a data key of", &key_arn);
        }
        record(
            engine,
            ctx,
            region,
            MadeCall {
                operation: DECRYPT_OPERATION,
                read_only: A_USE_OF_THE_KEY,
                on_key: &key_arn,
                request_parameters: ::serde_json::json!({
                    "keyId": key_arn,
                    "encryptionAlgorithm": "SYMMETRIC_DEFAULT",
                }),
                // The answer is the plaintext data key: key material, which no record carries.
                response_elements: None,
            },
        );
    }

    let mut taken: Vec<KeyGrant> = Vec::with_capacity(grants_wanted);
    while taken.len() < grants_wanted {
        match one_grant(engine, ctx, &client, region, &key_arn).await {
            Ok(grant) => taken.push(grant),
            Err(unserved) => {
                // Nothing is left holding permission on the key for a create that is not
                // going through.
                for grant in &taken {
                    retire_one(engine, ctx, &client, region, grant).await;
                }
                return unserved;
            }
        }
    }
    Admission::Admitted {
        key_arn,
        grants: taken,
    }
}

/// Take ONE grant, on the key already resolved to `key_arn`: the grant KMS minted, or the
/// reason there is none.
///
/// The grantee and the retiring principal are the SAME service principal — the one that took
/// the grant is the one that gives it back, since deleting the cluster is what retires it.
async fn one_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    client: &::aws_sdk_kms::Client,
    region: &str,
    key_arn: &str,
) -> Result<KeyGrant, Admission> {
    let principal = service_principal(region);
    let mut request = client
        .create_grant()
        .key_id(key_arn)
        .grantee_principal(&principal)
        .retiring_principal(&principal);
    for operation in GRANT_OPERATIONS {
        request = request.operations(::aws_sdk_kms::types::GrantOperation::from(operation));
    }
    let created = match request.send().await {
        Ok(created) => created,
        Err(error) => return Err(answered_about_the_key(&error, "take a grant on", key_arn)),
    };
    match created.grant_id {
        Some(grant_id) if !grant_id.is_empty() => {
            // The grant this service took for the caller, in the account's event history: the
            // terms the request stated, and the id KMS minted as what it answered with — a
            // grant id is what a key owner revokes by, and no part of it is key material.
            record(
                engine,
                ctx,
                region,
                MadeCall {
                    operation: CREATE_GRANT_OPERATION,
                    read_only: A_CHANGE_TO_THE_KEYS_GRANTS,
                    on_key: key_arn,
                    request_parameters: ::serde_json::json!({
                        "keyId": key_arn,
                        "granteePrincipal": principal,
                        "retiringPrincipal": principal,
                        "operations": GRANT_OPERATIONS,
                    }),
                    response_elements: Some(::serde_json::json!({"grantId": grant_id})),
                },
            );
            Ok(KeyGrant {
                key_arn: key_arn.to_string(),
                grant_id,
            })
        }
        // A grant KMS reported without an id is one nothing can retire, so it is not recorded
        // as one this cluster holds.
        _ => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                "KMS reported no GrantId for the grant this cluster needs on its key"
            );
            Err(Admission::Unknown)
        }
    }
}

/// Retire every grant in `grants`.
///
/// Best effort and reported nowhere: the cluster they were taken for is gone either way, and a
/// grant KMS no longer holds — one a key owner revoked, one on a key whose deletion is
/// scheduled — is already retired as far as this service is concerned. Each is retired at the
/// endpoint holding ITS OWN key, read from the key's ARN the same way the create resolved it.
pub async fn retire<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    grants: &[KeyGrant],
) {
    for grant in grants {
        let Some(client) =
            ::service_common::kms_key::endpoint_holding(ctx, region, &grant.key_arn)
        else {
            continue;
        };
        retire_one(engine, ctx, &client, region, grant).await;
    }
}

/// Retire ONE grant: the single `kms:RetireGrant` call of this module, so its two callers —
/// the delete, and the create backing out a refused request — make the same one.
async fn retire_one<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    client: &::aws_sdk_kms::Client,
    region: &str,
    grant: &KeyGrant,
) {
    if let Err(error) = client
        .retire_grant()
        .key_id(&grant.key_arn)
        .grant_id(&grant.grant_id)
        .send()
        .await
    {
        ::tracing::warn!(
            key_arn = ?grant.key_arn,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the KMS grant this cluster held on its key could not be retired"
        );
        // A call KMS did not serve is no call of the account's: the record of a failed call
        // belongs to the service that refused it.
        return;
    }
    record(
        engine,
        ctx,
        region,
        MadeCall {
            operation: RETIRE_GRANT_OPERATION,
            read_only: A_CHANGE_TO_THE_KEYS_GRANTS,
            on_key: &grant.key_arn,
            request_parameters: ::serde_json::json!({
                "keyId": grant.key_arn,
                "grantId": grant.grant_id,
            }),
            // Retiring a grant answers nothing.
            response_elements: None,
        },
    );
}

/// Whether the KMS call that RESOLVES the key only reports it: `kms:DescribeKey` "provides
/// detailed information about a KMS key" and changes nothing the account holds, which is what
/// CloudTrail records as the event's `readOnly`.
const A_READ_OF_THE_KEY: bool = true;

/// Whether minting a data key under the key only reports it: it does not — it is a
/// cryptographic use of the key, which is what a key owner audits.
const A_USE_OF_THE_KEY: bool = false;

/// Whether taking or retiring a grant only reports the key: it does not — each one changes
/// which authorizations the key carries, which is what `kms:ListGrants` then reports.
const A_CHANGE_TO_THE_KEYS_GRANTS: bool = false;

/// One call this service made to KMS, as the account's event history carries it.
///
/// The five travel together because they describe ONE call: the operation, whether it only
/// reported the key, the key it acted on, what it stated and what it answered. Grouping them
/// is also what keeps the one recorder of this module a single statement per call.
struct MadeCall<'a> {
    /// The KMS operation, as KMS's model names it.
    operation: &'a str,
    /// Whether the call only REPORTED the key, which is the record's `readOnly`.
    read_only: bool,
    /// The ARN of the key the call acted on, which the record carries as the resource it
    /// refers to — the pair a lookup by resource selects on. Only a key this service RESOLVED
    /// is stated there, since a record naming a resource nothing resolved would be reported to
    /// such a lookup as fact.
    on_key: &'a str,
    /// The call as the record states it, which is the record's `requestParameters`.
    request_parameters: ::serde_json::Value,
    /// What it answered with, for a call whose answer a record carries — `None` for a read,
    /// which CloudTrail records with none, and for an answer holding key material.
    response_elements: Option<::serde_json::Value>,
}

/// Record one call this service made to KMS for the caller of `ctx`, in the account's event
/// history (see the module docs).
fn record<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    made: MadeCall<'_>,
) {
    record_on_behalf_of(
        engine,
        ctx.parts(),
        OnBehalfOfCall {
            event_name: made.operation.to_string(),
            event_source: KMS_EVENT_SOURCE.to_string(),
            invoked_by: AUDITED_AS.to_string(),
            aws_region: region.to_string(),
            read_only: made.read_only,
            request_parameters: made.request_parameters,
            response_elements: made.response_elements,
            // The key the call acted on, as CloudTrail names a KMS key in an event's
            // `Resources`.
            resources: vec![AuditedResource::new(KEY_RESOURCE_TYPE, made.on_key)],
            // Only a call KMS SERVED is recorded here: a refused one is relayed to this
            // service's own caller instead.
            answered_as: None,
        },
        SystemTime::now(),
    );
}

/// How one failed KMS call is read: an answer KMS gave with a CLIENT status is its judgement
/// of a request that is entirely about the key — resolving it, encrypting under it, or taking
/// a grant on it — and is relayed as the answer it gave; anything else establishes nothing
/// (see the module docs). A 5xx is about KMS rather than about the key, whatever code travels
/// with it.
///
/// WHICH class the refusal falls in follows from the code KMS answered under: an authorization
/// failure is about this service's permission on the key, and every other answer is about the
/// key itself.
///
/// `attempted` names what was being done to the key, for the operator-visible line a non-answer
/// leaves behind.
fn answered_about_the_key<E>(
    error: &::aws_sdk_kms::error::SdkError<E, HttpResponse>,
    attempted: &str,
    kms_key: &str,
) -> Admission
where
    E: ProvideErrorMetadata + ::std::error::Error + 'static,
{
    let answered = error
        .raw_response()
        .filter(|response| response.status().is_client_error());
    // The front door's OWN refusal of a call that reached no service — an emulator with no KMS
    // mounted beside this one — is not KMS answering about the key, whatever status it carries
    // (`service_common::in_process_refusal`).
    let reached_nothing = error
        .raw_response()
        .and_then(|response| response.body().bytes())
        .is_some_and(::service_common::in_process_refusal::is_transport_refusal);
    let code = ProvideErrorMetadata::code(error).unwrap_or_default();
    if let (Some(answered), false, false) = (answered, code.is_empty(), reached_nothing) {
        let message = relayed(
            ProvideErrorMetadata::message(error).unwrap_or_default(),
            code,
            answered.status().as_u16(),
            &answered_request_id(answered.headers()),
        );
        return Admission::Refused(if code == ACCESS_DENIED_CODE {
            Refusal::Unauthorized(message)
        } else {
            Refusal::Unusable(message)
        });
    }
    // Visible to an operator: an answer nothing can be read from is not a judgement about the
    // key, so without this line it would be indistinguishable from a key the cluster was
    // encrypted under. The caller's own value is rendered in its escaped `Debug` form, so a key
    // identifier carrying a newline cannot forge a log line.
    ::tracing::warn!(
        kms_key = ?kms_key,
        attempted = attempted,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "KMS gave no answer about this key, so the reference is kept as given"
    );
    Admission::Unknown
}

/// What this service answers for an answer KMS GAVE about the key: KMS's OWN sentence, and the
/// clause naming the answer it came from — which service answered, the status it answered with,
/// its error code, the identifier of that answer and the proxy it came through, rendered by the
/// workspace's one rendering of that envelope
/// (`service_common::relayed_refusal::caught_exception_message`).
///
/// Everything in it comes from KMS's answer and nothing is worded here: this service opens the
/// relayed sentence with nothing of its own, so a client strips the clause to recover KMS's own
/// diagnostic. No exception CLASS is named either, for the same reason.
fn relayed(message: &str, code: &str, status: u16, request_id: &str) -> String {
    caught_exception_message(
        "",
        "",
        message,
        CaughtCall {
            service: KMS_SERVICE_NAME,
            status,
            code,
            request_id,
        },
    )
}

/// What this service answers for a key whose own `KeyState` admits no cryptographic use: the
/// state the key is in, in the same rendering a relayed answer is reported in — but stating no
/// call, because there was none. This is the metadata the resolving read already returned,
/// judged here, so the fields that describe a relayed answer have nothing to be read from
/// ([`NO_ANSWER`]) and the status is the one a message states for a call that was never
/// answered.
///
/// The variable part is the state KMS reported the key in; the rest is fixed for the class,
/// which is why no one state has a sentence of its own here.
fn unusable_state_message(key_state: &str) -> String {
    caught_exception_message(
        "",
        "",
        &format!("KMS Key is {key_state}"),
        CaughtCall {
            service: NO_ANSWER,
            status: 0,
            code: NO_ANSWER,
            request_id: NO_ANSWER,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the principal this service calls KMS as is its own endpoint name in the Region
    /// the key lives in, so a key owner reading a grant sees which Region's endpoint holds it.
    #[test]
    fn the_grantee_is_this_services_regional_endpoint_name() {
        // (the Region, the principal the grant carries)
        let rows = [
            ("us-west-2", "docdb-elastic.us-west-2.amazonaws.com"),
            ("eu-west-1", "docdb-elastic.eu-west-1.amazonaws.com"),
            ("ap-southeast-2", "docdb-elastic.ap-southeast-2.amazonaws.com"),
        ];
        for (region, expected) in rows {
            let principal = service_principal(region);
            assert_eq!(
                principal, expected,
                "case {region:?}: expected {expected:?}, got {principal:?}"
            );
        }
    }

    /// RULE: a refusal relaying a KMS answer carries KMS's own sentence and then the facts of
    /// the answer it came in; a refusal this service judged from metadata states the same
    /// rendering with nothing where a call would be.
    #[test]
    fn a_refusal_states_the_answer_it_came_from() {
        // (case, KMS's sentence, the code, the status, the expected message)
        let rows = [
            (
                "a key KMS resolves nothing for",
                "Key 'arn:aws:kms:us-west-2:000000000000:key/k' does not exist",
                "NotFoundException",
                400u16,
                "Key 'arn:aws:kms:us-west-2:000000000000:key/k' does not exist (Service: \
                 AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: r-1; \
                 Proxy: null)",
            ),
            (
                "an alias this Region holds no key under",
                "Alias arn:aws:kms:us-west-2:000000000000:alias/a is not found.",
                "NotFoundException",
                400,
                "Alias arn:aws:kms:us-west-2:000000000000:alias/a is not found. (Service: \
                 AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: r-1; \
                 Proxy: null)",
            ),
            (
                "a key no data key can be generated under",
                "You cannot generate a data key with an asymmetric CMK",
                "InvalidKeyUsageException",
                400,
                "You cannot generate a data key with an asymmetric CMK (Service: AWSKMS; \
                 Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: r-1; \
                 Proxy: null)",
            ),
        ];
        for (case, sentence, code, status, expected) in rows {
            let message = relayed(sentence, code, status, "r-1");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }

        // (the state KMS reported, the expected message)
        let states = [
            (
                "Disabled",
                "KMS Key is Disabled (Service: null; Status Code: 0; Error Code: null; \
                 Request ID: null; Proxy: null)",
            ),
            (
                "PendingDeletion",
                "KMS Key is PendingDeletion (Service: null; Status Code: 0; Error Code: null; \
                 Request ID: null; Proxy: null)",
            ),
        ];
        for (key_state, expected) in states {
            let message = unusable_state_message(key_state);
            assert_eq!(
                message, expected,
                "case {key_state:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
