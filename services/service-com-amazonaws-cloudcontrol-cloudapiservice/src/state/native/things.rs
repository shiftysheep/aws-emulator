// SPDX-License-Identifier: CC0-1.0

//! `AWS::IoT::Thing`, as it lives in the AWS IoT service's own thing registry.
//!
//! A thing is a resource of AWS IoT: `iot:CreateThing` registers one, `iot:DescribeThing`
//! reports it, `iot:ListThings` enumerates them, `iot:UpdateThing` changes the attributes it
//! carries and `iot:DeleteThing` removes it. The record of it lives in that service's state in
//! the same shared engine, so this provider holds a handle to THAT store and nothing of its
//! own: a thing this emulator holds is one Cloud Control API resolves whichever API created
//! it, a thing created through this API is one `iot:DescribeThing` then reports, and one AWS
//! IoT no longer holds is one Cloud Control API reports as not found.
//!
//! The resource model is the type's registry schema. Catalog source: the `AWS::IoT::Thing`
//! resource provider schema's `properties` — the `ThingName` the create supplies, the
//! `AttributePayload` carrying the thing's attributes, and the read-only `Arn` and `Id`, both
//! of which the owning record carries and the owning service computes. `primaryIdentifier` is
//! `/properties/ThingName`, the name the REQUEST supplies, which is why this type's identifier
//! is read off the model rather than minted (`crate::state::primary_identifiers`) — and why a
//! model that names none leaves the name to this service, the way a template that declares
//! none leaves it to CloudFormation.
//!
//! The thing registry is ONE namespace for the account rather than one per Region — the name
//! is the thing's identity and the `@httpLabel` of every single-thing operation — so a name is
//! resolved in that one registry, and the Region a resource operation carried travels only
//! into the ARN a create mints for the thing it registers (`iot::thing_arn`), exactly as that
//! service's own create does with the Region its caller signed for.

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_iot_awsiotservice::state as iot;

use super::{text, IotState, NativeRefusal, NativeResourceProvider};

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::IoT::Thing";

/// The property that carries the type's primary identifier, which the schema's
/// `primaryIdentifier` points at (`/properties/ThingName`).
const IDENTIFIER_PROPERTY: &str = "ThingName";

/// The thing's own ARN (`Arn`), which the schema declares read-only.
const ARN: &str = "Arn";

/// The id AWS IoT minted for the thing (`Id`), which the schema declares read-only.
const ID: &str = "Id";

/// The attributes the thing carries (`AttributePayload`), a structure whose only member is the
/// name/value map itself.
const ATTRIBUTE_PAYLOAD: &str = "AttributePayload";

/// The name/value map inside [`ATTRIBUTE_PAYLOAD`] (`AttributePayload.Attributes`), which is
/// the only member that definition declares.
const ATTRIBUTES: &str = "Attributes";

/// EVERY property this type's registry schema declares, which is the set a resource model of
/// it may carry and no more.
pub const DECLARED_PROPERTIES: &[&str] = &[ARN, ATTRIBUTE_PAYLOAD, ID, IDENTIFIER_PROPERTY];

/// The AWS IoT things of one engine, as Cloud Control API resources.
pub struct ThingProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<IotState>,
}

impl ThingProvider {
    /// The provider for the AWS IoT store THIS engine carries, or `None` when it carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        iot::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for ThingProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes: the write that carries the
    /// operation out, followed by the read it confirms the thing with.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["iot:CreateThing", "iot:DescribeThing"];
        const CHANGE: &[&str] = &["iot:UpdateThing", "iot:DescribeThing"];
        const REMOVE: &[&str] = &["iot:DeleteThing", "iot:DescribeThing"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The thing's own ARN, as the OWNING service builds it from the Region and the name.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(iot::thing_arn(region, identifier))
    }

    /// The name the thing a create describes will answer to: the one its model carries, or —
    /// for a model that names none, the schema's `ThingName` being optional — a name this
    /// service generates, the way CloudFormation names a resource a template leaves unnamed.
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        Some(
            properties
                .get(IDENTIFIER_PROPERTY)
                .and_then(Value::as_str)
                .map_or_else(|| super::generated_name(false, ""), str::to_string),
        )
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        self.state.lock().things.get(identifier).map(model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        // The registry's own order over the things is the name order a Cloud Control listing
        // of this type pages over, so the window below is the page it reports.
        super::window(&store.things, after, limit)
            .map(|(name, thing)| (name.clone(), model(thing)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = at;
        let desired = DesiredModel::read(identifier, properties, None)?;
        let mut store = self.state.lock();
        // `CreateThing` is idempotent on the thing's configuration — a repeat create with the
        // same configuration answers the record the first one left — so a name the registry
        // already holds is the verdict the HANDLER reports instead: a resource of this type is
        // already there, which is what Cloud Control API reports a create against.
        if store.things.contains_key(identifier) {
            return Err(NativeRefusal::AlreadyExists);
        }
        let configuration = iot::ThingConfiguration {
            attributes: desired.attributes.unwrap_or_default(),
            ..iot::ThingConfiguration::default()
        };
        let registered = store
            .register_thing(region, identifier.to_string(), configuration)
            .map_err(registration_refusal)?;
        Ok(model(&registered))
    }

    /// A thing's `ThingName` is its identity ("You can't change a thing's name after you
    /// create it") and its `Arn` and `Id` are read-only, so an update applies the attributes
    /// the model carries and nothing else.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let (_, _) = (region, at);
        let mut store = self.state.lock();
        let held = store
            .things
            .get(identifier)
            .map(Held::of)
            .ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredModel::read(identifier, properties, Some(&held))?;
        // The resource MODEL is the whole desired state of the thing, so the attributes it
        // carries are what the thing holds afterwards: the update replaces the stored set
        // rather than merging into it, which is `AttributePayload$merge` left unset.
        let update = iot::ThingUpdate {
            attributes: Some(iot::AttributeUpdate {
                attributes: desired.attributes.unwrap_or_default(),
                merge: false,
            }),
            ..iot::ThingUpdate::default()
        };
        let updated = store
            .update_thing(identifier, update)
            .map_err(update_refusal)?;
        Ok(model(&updated))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let (_, _) = (region, at);
        let mut store = self.state.lock();
        let Some(held) = store.things.get(identifier) else {
            return Err(NativeRefusal::NotFound);
        };
        // "You can't delete a thing that has attached principals": the owning service refuses
        // such a delete in its own words, and so does the handler that calls it — the thing is
        // left exactly as it was for the caller to detach and delete.
        if !held.principals.is_empty() {
            return Err(NativeRefusal::Rejected(
                iot::attached_principals_thing_deletion_message(&held.thing_name),
            ));
        }
        store
            .things
            .remove(identifier)
            .map(|_| ())
            .ok_or(NativeRefusal::NotFound)
    }
}

/// The resource model one thing renders as — the schema's properties the owning record
/// carries.
///
/// `AttributePayload` is reported for every thing, carrying the attribute map the registry
/// holds, because the type's READ handler builds it from the attributes `iot:DescribeThing`
/// reports: a thing carrying none reports the empty map rather than no payload, so the pointer
/// a patch addresses an attribute by is in the model of every thing.
fn model(thing: &iot::RegisteredThing) -> Value {
    let mut model = Map::new();
    model.insert(
        IDENTIFIER_PROPERTY.to_string(),
        Value::from(thing.thing_name.clone()),
    );
    model.insert(ID.to_string(), Value::from(thing.thing_id.clone()));
    model.insert(ARN.to_string(), Value::from(thing.thing_arn.clone()));
    let attributes: Map<String, Value> = thing
        .configuration
        .attributes
        .iter()
        .map(|(name, value)| (name.clone(), Value::from(value.clone())))
        .collect();
    model.insert(
        ATTRIBUTE_PAYLOAD.to_string(),
        Value::Object(Map::from_iter([(
            ATTRIBUTES.to_string(),
            Value::Object(attributes),
        )])),
    );
    Value::Object(model)
}

/// The owning service's refusal of a thing REGISTRATION, as the handler that called it
/// reports it.
///
/// A name the registry already holds under a different configuration is the resource being
/// there ([`NativeRefusal::AlreadyExists`]), the registry being full is that service's own
/// quota ([`NativeRefusal::AtCapacity`]), and every other reason is a record of that service
/// the model named and it does not hold — none of which one value of the model settles, so
/// each travels as that service's own sentence.
fn registration_refusal(refusal: iot::ThingRegistrationRefusal) -> NativeRefusal {
    match refusal {
        iot::ThingRegistrationRefusal::AlreadyRegistered(_) => NativeRefusal::AlreadyExists,
        iot::ThingRegistrationRefusal::RegistryFull => NativeRefusal::AtCapacity(refusal.message()),
        other => NativeRefusal::Rejected(other.message()),
    }
}

/// The owning service's refusal of a thing UPDATE, as the handler that called it reports it: a
/// name the registry does not hold is the resource not being there, and every other reason is
/// that service's own answer about the record.
fn update_refusal(refusal: iot::ThingUpdateRefusal) -> NativeRefusal {
    match refusal {
        iot::ThingUpdateRefusal::MissingThing(_) => NativeRefusal::NotFound,
        other => NativeRefusal::Rejected(other.message()),
    }
}

/// What the owning service already HOLDS for a thing a model is read against: the values the
/// read-only properties may be carried with, and nothing else.
struct Held {
    /// The thing's own ARN.
    arn: String,
    /// The id AWS IoT minted for it.
    id: String,
}

impl Held {
    /// What `thing` holds, read off the stored record.
    fn of(thing: &iot::RegisteredThing) -> Self {
        Self {
            arn: thing.thing_arn.clone(),
            id: thing.thing_id.clone(),
        }
    }
}

/// What a resource model asks a thing to be: the properties this path APPLIES.
struct DesiredModel {
    /// The attributes it is to carry, or `None` for a model carrying no `AttributePayload` at
    /// all — which asks for a thing with no attributes.
    attributes: Option<BTreeMap<String, String>>,
}

impl DesiredModel {
    /// Read `properties` as the model of the thing `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// `held` is what the owning service already holds for the thing, where one is there: the
    /// read-only properties may be CARRIED — every read reports them, so a model a client
    /// round-trips carries them — but only with the value the thing already answers to. A
    /// CREATE has none to compare against, so a model that names one at all asks for a value
    /// nothing could have assigned yet.
    fn read(
        identifier: &str,
        properties: &Value,
        held: Option<&Held>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self { attributes: None };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => super::require_value(property, value, identifier)?,
                ARN => super::require_held(
                    TYPE_NAME,
                    property,
                    value,
                    held.map(|held| held.arn.as_str()),
                )?,
                ID => super::require_held(
                    TYPE_NAME,
                    property,
                    value,
                    held.map(|held| held.id.as_str()),
                )?,
                ATTRIBUTE_PAYLOAD => desired.attributes = Some(attributes_of(value)?),
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }
}

/// The attribute map an `AttributePayload` carries, or why it is not one.
///
/// The definition declares exactly one member and `additionalProperties: false`, so a payload
/// carrying anything else is no payload of the type; the map itself is name/value text, which
/// is what the owning service's `attributePayload` member takes.
fn attributes_of(value: &Value) -> Result<BTreeMap<String, String>, NativeRefusal> {
    let Some(payload) = value.as_object() else {
        return Err(NativeRefusal::Invalid(format!(
            "{ATTRIBUTE_PAYLOAD} must be an object carrying {ATTRIBUTES}"
        )));
    };
    let mut attributes = BTreeMap::new();
    for (member, carried) in payload {
        if member != ATTRIBUTES {
            return Err(NativeRefusal::Invalid(format!(
                "{member} is not a member of {ATTRIBUTE_PAYLOAD}"
            )));
        }
        let Some(named) = carried.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{ATTRIBUTES} must be a map of attribute names to values"
            )));
        };
        for (name, attribute) in named {
            attributes.insert(name.clone(), text(name, attribute)?);
        }
    }
    Ok(attributes)
}
