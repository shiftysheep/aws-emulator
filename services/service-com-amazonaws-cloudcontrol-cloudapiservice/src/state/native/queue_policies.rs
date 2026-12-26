// SPDX-License-Identifier: CC0-1.0

//! The ACCESS POLICY of an Amazon SQS queue, as the resource types that carry one:
//! `AWS::SQS::QueuePolicy` and `AWS::SQS::QueueInlinePolicy`.
//!
//! A queue's access policy is not a resource of Amazon SQS's own — it IS that queue's `Policy`
//! attribute, "the queue's policy. A valid Amazon Web Services policy" — so a resource of
//! either type is the document ON a queue: `sqs:SetQueueAttributes` writes it,
//! `sqs:GetQueueAttributes` reports it, and writing the attribute empty is how a queue stops
//! carrying one. This provider therefore holds a handle to the Amazon SQS store and nothing of
//! its own: a policy Cloud Control API applies is the document that service's own reads report
//! and its own gates decide every call against, and a queue that carries none holds no resource
//! of these types.
//!
//! The two types differ only in which property names the queues the document goes on —
//! `AWS::SQS::QueuePolicy` names them in `Queues`, "the URLs of the queues to which you want to
//! add the policy", and `AWS::SQS::QueueInlinePolicy` names the one queue it belongs to in
//! `Queue` — which is why one provider stands behind both ([`PolicyKind`]).
//!
//! ## What identifies one
//!
//! A policy has no identity of its own: what identifies it is the queue whose policy it is. So
//! the primary identifier of a resource of either type is the url of that queue — the identifier
//! Amazon SQS assigns the queue and the handle a client already holds for it — and that is the
//! value a `ProgressEvent` reports and the value `GetResource`, `UpdateResource` and
//! `DeleteResource` take back. `AWS::SQS::QueueInlinePolicy` carries it as the `Queue` property
//! its schema points `primaryIdentifier` at; `AWS::SQS::QueuePolicy` carries it as the read-only
//! `Id` its own schema points there, which no desired state states and this handler assigns from
//! the queues the declaration names ([`QueuePolicyProvider::assigned_identifier`]). A declaration
//! that names SEVERAL queues puts one document on each, so what identifies that resource is all
//! of them: their urls joined by the registry's own delimiter for an identifier made of several
//! parts ([`crate::state::COMPOUND_IDENTIFIER_DELIMITER`]), which for the one-queue declaration
//! is the bare queue url.
//!
//! ## The resource model
//!
//! The model is the type's registry schema. Catalog source: each type's resource provider
//! schema's `properties` — `PolicyDocument` and `Queues` (with the read-only `Id`) for
//! `AWS::SQS::QueuePolicy`, `PolicyDocument` and `Queue` for `AWS::SQS::QueueInlinePolicy`,
//! both of which declare the document and the queue property `required`. `PolicyDocument` is
//! declared as an object OR the JSON text of one, and the attribute holds TEXT, so a model may
//! carry either and a read reports the document the queue holds — the same reading the
//! CloudFormation provisioner of these two types reports a deployed policy by.

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_sqs_amazonsqs::state as sqs;

use super::{require_value, Announced, IamState, NativeRefusal, NativeResourceProvider, SqsState};

/// The `TypeName` of the policy over a LIST of queues.
pub const QUEUE_POLICY_TYPE_NAME: &str = "AWS::SQS::QueuePolicy";

/// The `TypeName` of the policy of ONE queue.
pub const QUEUE_INLINE_POLICY_TYPE_NAME: &str = "AWS::SQS::QueueInlinePolicy";

/// The read-only property `AWS::SQS::QueuePolicy`'s schema points its `primaryIdentifier` at
/// (`/properties/Id`), which this handler assigns from the queues the declaration names.
const ID: &str = "Id";

/// The queues `AWS::SQS::QueuePolicy` applies its document to (`Queues`), which that schema
/// declares create-only.
const QUEUES: &str = "Queues";

/// The one queue `AWS::SQS::QueueInlinePolicy` belongs to (`Queue`), which is the property its
/// schema points `primaryIdentifier` at.
const QUEUE: &str = "Queue";

/// The policy document itself (`PolicyDocument`), which both schemas declare `required` and as
/// either an object or the JSON text of one.
const POLICY_DOCUMENT: &str = "PolicyDocument";

/// Every property `AWS::SQS::QueuePolicy`'s schema declares.
pub const QUEUE_POLICY_DECLARED_PROPERTIES: &[&str] = &[ID, POLICY_DOCUMENT, QUEUES];

/// Every property `AWS::SQS::QueueInlinePolicy`'s schema declares.
pub const QUEUE_INLINE_POLICY_DECLARED_PROPERTIES: &[&str] = &[POLICY_DOCUMENT, QUEUE];

/// The Amazon SQS client this type's handler reaches the owning service through, named as that
/// client's rendering of an exception names the service — the same client the queue type's own
/// handler relays through, since both act on a queue.
const SDK_CLIENT: &str = "Sqs";

/// The value that takes a queue's policy away: "you can remove the ... attribute by setting it
/// to an empty string", which is how a queue stops carrying a `Policy` at all.
const NO_POLICY: &str = "";

/// Which of the two policy types a provider stands behind.
///
/// They differ in exactly two things — the property that names the queues, and whether the
/// identifier is a property of its own — so the rest of the handler is one body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PolicyKind {
    /// `AWS::SQS::QueuePolicy`: the document over the queues `Queues` names, identified by the
    /// read-only `Id` this handler assigns.
    OverQueues,
    /// `AWS::SQS::QueueInlinePolicy`: the document of the one queue `Queue` names, which is
    /// also what identifies it.
    OfOneQueue,
}

impl PolicyKind {
    /// The `TypeName` of this kind.
    fn type_name(self) -> &'static str {
        match self {
            Self::OverQueues => QUEUE_POLICY_TYPE_NAME,
            Self::OfOneQueue => QUEUE_INLINE_POLICY_TYPE_NAME,
        }
    }

    /// The property the type's schema points its `primaryIdentifier` at.
    fn identifier_property(self) -> &'static str {
        match self {
            Self::OverQueues => ID,
            Self::OfOneQueue => QUEUE,
        }
    }

    /// The property that names the queues the document goes on.
    fn queue_property(self) -> &'static str {
        match self {
            Self::OverQueues => QUEUES,
            Self::OfOneQueue => QUEUE,
        }
    }
}

/// The access policies of one engine's Amazon SQS queues, as Cloud Control API resources.
pub struct QueuePolicyProvider {
    /// Which of the two types this provider answers for.
    kind: PolicyKind,
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<SqsState>,
    /// The account's identity records, which decide the one question about a policy document
    /// this handler cannot answer from the document alone: whether each `AWS` principal it
    /// names exists. `None` where this engine carries no such store, which leaves that
    /// question unasked exactly as the owning service's own write leaves it.
    account: Option<::engine::ServiceState<IamState>>,
    /// The `host[:port]` the queue urls this provider reports name, read off what the owning
    /// service announces to this caller ([`Announced::sqs_endpoint`]).
    announced: Option<String>,
}

impl QueuePolicyProvider {
    /// The provider for `AWS::SQS::QueuePolicy` over the Amazon SQS store THIS engine carries,
    /// or `None` when it carries none.
    pub fn over_queues<Eng: Send + Sync + 'static>(
        engine: &Eng,
        announced: &Announced,
    ) -> Option<Self> {
        Self::for_engine(engine, announced, PolicyKind::OverQueues)
    }

    /// The provider for `AWS::SQS::QueueInlinePolicy`, see [`Self::over_queues`].
    pub fn of_one_queue<Eng: Send + Sync + 'static>(
        engine: &Eng,
        announced: &Announced,
    ) -> Option<Self> {
        Self::for_engine(engine, announced, PolicyKind::OfOneQueue)
    }

    fn for_engine<Eng: Send + Sync + 'static>(
        engine: &Eng,
        announced: &Announced,
        kind: PolicyKind,
    ) -> Option<Self> {
        sqs::service_state(engine).map(|state| Self {
            kind,
            state,
            account: ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(
                engine,
            ),
            announced: announced.sqs_endpoint().map(str::to_string),
        })
    }

    /// The url THIS provider reports for the queue called `name` in `region` — the one rule
    /// every type whose identifier is a queue url composes one by ([`super::queues`]).
    fn url(&self, region: &str, name: &str) -> String {
        super::queues::reported_url(self.announced.as_deref(), region, name)
    }

    /// The names of the queues `identifier` names, in the order it names them, or `None` for a
    /// value that names no queue of this account at all.
    ///
    /// A resource of either type is identified by the queue whose policy it is, so the
    /// reference is one queue url — resolved by the `/<accountId>/<QueueName>` path it carries
    /// rather than by its authority, exactly as the owning service resolves a `QueueUrl` a
    /// request supplies, which is what lets a client hand back a handle it was given at one
    /// endpoint of this emulator through another. The policy over SEVERAL queues is identified
    /// by all of their urls, joined by the registry's delimiter (see the module docs).
    fn queue_names(&self, identifier: &str) -> Option<Vec<String>> {
        let references: Vec<&str> = match self.kind {
            PolicyKind::OverQueues => identifier
                .split(crate::state::COMPOUND_IDENTIFIER_DELIMITER)
                .collect(),
            PolicyKind::OfOneQueue => vec![identifier],
        };
        let mut names = Vec::with_capacity(references.len());
        for reference in references {
            names.push(sqs::queue_name_from_url(reference)?.to_string());
        }
        (!names.is_empty()).then_some(names)
    }

    /// The identifier the policy on the queues `names` lists answers to: their urls as THIS
    /// reader reports them, joined by the registry's delimiter where there is more than one.
    fn identifier_of(&self, region: &str, names: &[String]) -> String {
        names
            .iter()
            .map(|name| self.url(region, name))
            .collect::<Vec<String>>()
            .join(&crate::state::COMPOUND_IDENTIFIER_DELIMITER.to_string())
    }

    /// How a refusal states what a reference to a resource of this type has to be: in the form
    /// of a url THIS reader reports, so the example a caller is shown is an address it can
    /// really use.
    fn queue_url_requirement(&self) -> String {
        format!(
            "{} must be the url of a queue of this account, in the form {}",
            self.kind.queue_property(),
            self.url("<region>", "<QueueName>")
        )
    }

    /// The resource model the policy `document` on the queues `names` lists renders as: the
    /// schema's properties, each carrying what the owning store holds.
    fn model(&self, region: &str, names: &[String], document: &str) -> Value {
        let urls: Vec<String> = names.iter().map(|name| self.url(region, name)).collect();
        let mut model = Map::new();
        match self.kind {
            PolicyKind::OverQueues => {
                model.insert(
                    ID.to_string(),
                    Value::from(self.identifier_of(region, names)),
                );
                model.insert(
                    QUEUES.to_string(),
                    Value::Array(urls.into_iter().map(Value::from).collect()),
                );
            }
            PolicyKind::OfOneQueue => {
                model.insert(
                    QUEUE.to_string(),
                    Value::from(urls.first().cloned().unwrap_or_default()),
                );
            }
        }
        model.insert(POLICY_DOCUMENT.to_string(), Value::from(document));
        Value::Object(model)
    }

    /// What `properties` asks the policy on `identifier` to be — the queues it goes on and the
    /// document itself — or why the owning service's handler would not take it.
    ///
    /// The queue property is CREATE-ONLY in both schemas and is what the resource is identified
    /// by, so a model is held to the queues the identifier names: a resource never answers to
    /// an identifier other than the one its own model describes, whichever operation carries
    /// the model.
    fn desired(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
    ) -> Result<DesiredPolicy, NativeRefusal> {
        let addressed = self
            .queue_names(identifier)
            .ok_or_else(|| NativeRefusal::Invalid(self.queue_url_requirement()))?;
        let desired = self.read_model(identifier, properties)?;
        if desired.names != addressed {
            return Err(NativeRefusal::Invalid(format!(
                "{} of this resource names {}",
                self.kind.queue_property(),
                self.identifier_of(region, &addressed)
            )));
        }
        Ok(desired)
    }

    /// Read `properties` as a model of this type, property by property.
    fn read_model(
        &self,
        identifier: &str,
        properties: &Value,
    ) -> Result<DesiredPolicy, NativeRefusal> {
        let type_name = self.kind.type_name();
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{type_name} requires a resource model of its properties"
            )));
        };
        let (mut names, mut document) = (None, None);
        for (property, value) in model {
            match property.as_str() {
                // The read-only identifier may be CARRIED — a read reports it, so a model a
                // client round-trips carries it — but only with the value the resource already
                // answers to.
                ID if self.kind == PolicyKind::OverQueues => {
                    require_value(property, value, identifier)?;
                }
                QUEUES if self.kind == PolicyKind::OverQueues => {
                    names = Some(self.named_queues(value)?);
                }
                QUEUE if self.kind == PolicyKind::OfOneQueue => {
                    names = Some(self.named_queues(value)?);
                }
                POLICY_DOCUMENT => document = Some(document_text(value)?),
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {type_name}"
                    )));
                }
            }
        }
        // Both schemas declare the document and the queue property `required`: a model without
        // either describes no policy on any queue.
        let (Some(names), Some(document)) = (names, document) else {
            return Err(NativeRefusal::Invalid(format!(
                "{type_name} requires {POLICY_DOCUMENT} and {}",
                self.kind.queue_property()
            )));
        };
        Ok(DesiredPolicy { names, document })
    }

    /// The names of the queues the model's queue property names — a list of urls for the type
    /// that names several, one url for the type that names one.
    fn named_queues(&self, value: &Value) -> Result<Vec<String>, NativeRefusal> {
        let references: Vec<&Value> = match self.kind {
            PolicyKind::OverQueues => value
                .as_array()
                .ok_or_else(|| {
                    NativeRefusal::Invalid(format!("{QUEUES} must be a list of queue urls"))
                })?
                .iter()
                .collect(),
            PolicyKind::OfOneQueue => vec![value],
        };
        let mut names = Vec::with_capacity(references.len());
        for reference in references {
            let name = reference
                .as_str()
                .and_then(sqs::queue_name_from_url)
                .ok_or_else(|| NativeRefusal::Invalid(self.queue_url_requirement()))?;
            names.push(name.to_string());
        }
        if names.is_empty() {
            return Err(NativeRefusal::Invalid(self.queue_url_requirement()));
        }
        Ok(names)
    }

    /// Judge `document` the way the owning service judges a `Policy` it is asked to store, and
    /// answer the binding its save takes.
    ///
    /// Every rule that service applies to the attribute: the value's own form, the published
    /// counts the document is held to, and the statements it can act on — including whether
    /// each `AWS` principal it names exists, which the account's identity records decide and
    /// which is also what the save BINDS the document's principals against
    /// ([`sqs::stored_policy_principals`]). Taken before the queue store is locked, since it
    /// is about the document rather than about any queue.
    fn accepted_document(&self, document: &str) -> Result<BTreeMap<String, String>, NativeRefusal> {
        let supplied = sqs::AttributeMap::from_iter([(
            sqs::POLICY.to_string(),
            document.to_string(),
        )]);
        // The form the attribute itself takes, which for the policy is that the value is a JSON
        // document at all and within the size that attribute admits.
        if let Err(refused) = sqs::validate_attributes(&supplied, false, false) {
            return Err(match refused {
                sqs::AttributeRefusal::Name(error) => {
                    NativeRefusal::Rejected(self.detail(error.message))
                }
                sqs::AttributeRefusal::Value(error) => {
                    NativeRefusal::Invalid(self.detail(error.message))
                }
            });
        }
        // The published counts a submitted document is held to: its statements, and the
        // principals and conditions of each.
        if let Some(refusal) = sqs::policy_limit_refusal(document) {
            return Err(NativeRefusal::Rejected(match refusal {
                sqs::PolicyLimitRefusal::AttributeValue(error) => self.detail(error.message),
                sqs::PolicyLimitRefusal::Limit(message) => message,
            }));
        }
        let held = self.account.as_ref().map(::engine::ServiceState::lock);
        if let Some(refusal) =
            sqs::authorization::policy_refusal_for(held.as_deref(), document)
        {
            return Err(NativeRefusal::Rejected(match refusal {
                sqs::authorization::PolicyRefusal::Document(error) => self.detail(error.message),
                sqs::authorization::PolicyRefusal::ActionName(message) => message,
            }));
        }
        // The binding is taken over the document AS STORED, which is the form the attribute
        // holds it in and therefore the one a later read and every decision see.
        Ok(sqs::stored_policy_principals::bound_policy_principals_for(
            held.as_deref(),
            Some(&sqs::authorization::normalised_policy(document)),
        ))
    }

    /// The sentence a modelled refusal of the owning service carries. Every one of them states
    /// a message; a shape that somehow carries none names the type instead of stating an empty
    /// diagnostic.
    fn detail(&self, message: Option<String>) -> String {
        message.unwrap_or_else(|| format!("{} was refused by Amazon SQS", self.kind.type_name()))
    }
}

impl NativeResourceProvider for QueuePolicyProvider {
    fn type_name(&self) -> &'static str {
        self.kind.type_name()
    }

    fn identifier_property(&self) -> &'static str {
        self.kind.identifier_property()
    }

    /// The owning service's call this provider's handler makes, whichever operation it is
    /// carrying out: `sqs:SetQueueAttributes`, which writes the queue's `Policy` — and, with the
    /// attribute empty, is also what takes the policy away.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        /// The one call every operation of these types makes.
        const WRITE: &[&str] = &["sqs:SetQueueAttributes"];
        match operation {
            crate::state::OPERATION_CREATE
            | crate::state::OPERATION_UPDATE
            | crate::state::OPERATION_DELETE => WRITE,
            _ => &[],
        }
    }

    /// The exception this type's handler relays is its Amazon SQS client's ([`SDK_CLIENT`]).
    fn relayed_client(&self) -> Option<&'static str> {
        Some(SDK_CLIENT)
    }

    /// The resource a call of this handler is decided against: the queue whose attribute is
    /// written, named by the ARN the owning service builds for it.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        let names = self.queue_names(identifier)?;
        Some(sqs::queue_arn(region, names.first()?))
    }

    /// The identifier the policy a create describes will answer to, for the type whose schema
    /// declares its `Id` read-only: the url of the queue the document goes on, and the urls of
    /// all of them where the declaration names several (see the module docs).
    ///
    /// `AWS::SQS::QueueInlinePolicy` answers `None` here: its identifier is the `Queue` its own
    /// desired state states, which is the rule every type whose model carries its identifier
    /// follows ([`crate::state::derive_identifier`]).
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        if self.kind != PolicyKind::OverQueues {
            return None;
        }
        let names = self.named_queues(properties.get(QUEUES)?).ok()?;
        Some(self.identifier_of(region, &names))
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let names = self.queue_names(identifier)?;
        let store = self.state.lock();
        let mut document: Option<String> = None;
        for name in &names {
            // The resource is the document ON those queues, so a queue that is gone or carries
            // none holds no resource of this type to report.
            let carried = store.queue(region, name)?.policy()?;
            match &document {
                Some(held) if held != carried => return None,
                Some(_) => {}
                None => document = Some(carried.to_string()),
            }
        }
        Some(self.model(region, &names, &document?))
    }

    /// The policies of this Region's queues, in identifier order.
    ///
    /// A resource of either type is the document on a queue, so what the owning store holds is
    /// one policy per queue: every queue of the Region that carries a `Policy` is one resource,
    /// identified by that queue's url. The store holds one Region's queues by name and every
    /// url of a Region shares the same prefix, so that order IS the identifier order a listing
    /// pages over.
    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let store = self.state.lock();
        store
            .queues_in(region)
            .filter_map(|queue| {
                let document = queue.policy()?;
                let url = self.url(region, &queue.name);
                let names = vec![queue.name.clone()];
                Some((url, self.model(region, &names, document)))
            })
            .filter(|(url, _)| after.is_none_or(|after| url.as_str() > after))
            .take(limit)
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let desired = self.desired(region, identifier, properties)?;
        let bound = self.accepted_document(&desired.document)?;
        let mut store = self.state.lock();
        for name in &desired.names {
            // The attribute is written on a queue the owning service holds: one it does not is
            // that service's own verdict about the call this handler makes.
            let Some(queue) = store.queue(region, name) else {
                return Err(NativeRefusal::Rejected(
                    sqs::QUEUE_DOES_NOT_EXIST_MESSAGE.to_string(),
                ));
            };
            // The resource IS the document on the queue, so a queue already carrying one
            // already holds the resource this create would make.
            if queue.policy().is_some() {
                return Err(NativeRefusal::AlreadyExists);
            }
        }
        Ok(self.written(&mut store, region, &desired, &bound, at))
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let desired = self.desired(region, identifier, properties)?;
        let bound = self.accepted_document(&desired.document)?;
        let mut store = self.state.lock();
        for name in &desired.names {
            // A queue that is gone, or one that carries no document, holds no resource of this
            // type for an update to apply a new document to.
            let carries = store
                .queue(region, name)
                .is_some_and(|queue| queue.policy().is_some());
            if !carries {
                return Err(NativeRefusal::NotFound);
            }
        }
        Ok(self.written(&mut store, region, &desired, &bound, at))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let names = self
            .queue_names(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        let mut store = self.state.lock();
        for name in &names {
            let carries = store
                .queue(region, name)
                .is_some_and(|queue| queue.policy().is_some());
            if !carries {
                return Err(NativeRefusal::NotFound);
            }
        }
        // The queues the policy was on stop carrying a document, which is the state the delete
        // asks for: the resource is that document, so removing it IS the attribute being
        // written empty.
        put_policy(&mut store, region, &names, NO_POLICY, &BTreeMap::new(), at);
        Ok(())
    }
}

impl QueuePolicyProvider {
    /// Write the document a model asks for onto every queue it names, answering the model the
    /// owning store then holds for the resource.
    fn written(
        &self,
        store: &mut SqsState,
        region: &str,
        desired: &DesiredPolicy,
        bound: &BTreeMap<String, String>,
        at: SystemTime,
    ) -> Value {
        put_policy(store, region, &desired.names, &desired.document, bound, at);
        let stored = desired
            .names
            .first()
            .and_then(|name| store.queue(region, name))
            .and_then(sqs::Queue::policy)
            .unwrap_or_default()
            .to_string();
        self.model(region, &desired.names, &stored)
    }
}

/// What a resource model asks a queue policy to be.
struct DesiredPolicy {
    /// The names of the queues the document goes on, in the order the model names them.
    names: Vec<String>,
    /// The document itself, as the `Policy` attribute carries it.
    document: String,
}

/// Write `document` as the `Policy` of every queue `names` lists, as of `at` — or take the
/// attribute away where `document` holds no text ([`NO_POLICY`]).
///
/// Stored through the owning service's own writer, so the document is held in the normalised
/// form every read of it reports and an empty value leaves the queue carrying no `Policy` at
/// all. `bound` is the binding the save takes over the document's account principals, which is
/// recorded beside it exactly as that service's own write records it.
fn put_policy(
    store: &mut SqsState,
    region: &str,
    names: &[String],
    document: &str,
    bound: &BTreeMap<String, String>,
    at: SystemTime,
) {
    let supplied: BTreeMap<String, String> =
        BTreeMap::from([(sqs::POLICY.to_string(), document.to_string())]);
    for name in names {
        let Some(queue) = store.queue_mut(region, name) else {
            continue;
        };
        sqs::apply_attributes(&mut queue.attributes, supplied.iter());
        queue.policy_principal_ids = bound.clone();
        queue.last_modified_at = at;
    }
}

/// The text a `PolicyDocument` carries, or why it is not a document at all.
///
/// Both schemas declare the property as an object or as the JSON text of one, and the attribute
/// that holds it is text, so an object is carried as its own compact JSON — the conversion the
/// owning service states for a value a resource model declares typed ([`sqs::attribute_text`]).
/// Any other JSON form describes no policy document.
fn document_text(value: &Value) -> Result<String, NativeRefusal> {
    if !value.is_object() && !value.is_string() {
        return Err(NativeRefusal::Invalid(format!(
            "{POLICY_DOCUMENT} must be a policy document, as an object or as its JSON text"
        )));
    }
    Ok(sqs::attribute_text(value))
}
