// SPDX-License-Identifier: CC0-1.0

//! The SPECIFICATION an ec2Query request states by naming none of its members, and the
//! operations that SERVE such a request rather than refusing it.
//!
//! ## The rule this implements
//!
//! An ec2Query request states its input as a flat list of `<key>=<value>` pairs, where the key
//! is the dotted path of the member each value belongs to
//! (`TunnelOptions.Phase1LifetimeSeconds`). A STRUCTURE therefore has no key of its own on that
//! wire: it is present only through the keys of its members, so a specification carrying NO
//! member puts nothing in the list at all, and a request that states an empty specification and
//! one that omits the member are the SAME bytes.
//!
//! WHAT EC2 DOES WITH SUCH A REQUEST is a fact of the operation, recorded by its callers, and
//! the recorded traffic has it both ways: `CreateFleet` and `CreateClientVpnEndpoint` refuse one
//! for the specification it states nothing under, while `ModifyVpnTunnelOptions` SERVES one —
//! its `TunnelOptions` names the tunnel options to CHANGE, so a request that names none of them
//! changes no option, and the change it does ask for (`PreSharedKeyStorage`) is made. So the
//! operations that serve it are recorded here ([`SERVED_EMPTY_SPECIFICATION_MEMBERS`]) exactly
//! as the operations whose own wording for an absent member differs are
//! ([`crate::state::CORE_PARAMETER_VALIDATOR_INPUT_SHAPES`]), and every operation not recorded
//! keeps the refusal the framework and this service already word for it
//! ([`crate::state::absent_required_member_message`]) — nothing is served on evidence that is
//! not there.
//!
//! For a member that IS recorded, the reading is about the member rather than about the request:
//! the empty specification is handed over whatever else the request carries, so every member of
//! that specification merges from one place and no handler has to ask whether the caller stated
//! the member at all.
//!
//! ## How it is read
//!
//! The shape at a nested position becomes known only when the framework's walk reads it — a
//! member schema carries its own name and kind rather than the shape it targets (the limit
//! [`super::member_at`] states) — so the reading rides along that walk, exactly as the reading
//! of a boolean parameter and the one that refuses an undeclared parameter do
//! ([`super::boolean_parameters`], [`super::unrecognized_parameters`]): [`Specified`] wraps the
//! reader the framework would have read the request with and, at each structure it reaches,
//! hands the consumer an EMPTY reading of every recorded specification member the request stated
//! nothing under. Every reading of a VALUE is the wrapped reader's, untouched.
//!
//! ## What it costs a request it is not about
//!
//! One pass over the members of each structure the walk reads, and nothing else: a shape that
//! declares no recorded specification member allocates nothing and reads nothing extra.

use ::aws_smithy_schema::serde::{SerdeError, ShapeDeserializer};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};

use super::boolean_parameters::Position;

/// The `@required` STRUCTURE members EC2 was recorded SERVING a request that states none of
/// their own members under, by the shape that declares them: `(shape, member)`.
///
/// Keyed by the DECLARING shape, which is the one key that names a member of ONE operation, so
/// every request of that operation reads that member one way — and a member of the same name on
/// another operation keeps that operation's own answer. The requiredness and the structure
/// target of each entry are the MODEL's, held against the shipped model by the suite
/// `tests/all/required_specification_members.rs`, so an entry cannot name a member the model
/// does not declare that way.
///
/// One entry per recording, with the check it was read from named beside it, exactly as the
/// other recorded per-operation facts of this crate are
/// ([`crate::state::RECORDED_PARAMETER_GROUP_ONLY_REFUSALS`]).
pub const SERVED_EMPTY_SPECIFICATION_MEMBERS: &[(&str, &str)] = &[
    // "The tunnel options to modify" (`ModifyVpnTunnelOptionsRequest$TunnelOptions`): a request
    // that states an empty specification beside a `PreSharedKeyStorage` is SERVED — it moves
    // that one tunnel's key into the connection's Secrets Manager secret and changes no tunnel
    // option — so the specification it states nothing under is the one it stated empty.
    ("ModifyVpnTunnelOptionsRequest", "TunnelOptions"),
];

/// Whether `member` of the shape named `shape` is one of the recorded specification members an
/// ec2Query request states by stating nothing ([`SERVED_EMPTY_SPECIFICATION_MEMBERS`]).
fn is_a_served_empty_specification(shape: &str, member: &Schema) -> bool {
    let Some(member_name) = member.member_name() else {
        return false;
    };
    SERVED_EMPTY_SPECIFICATION_MEMBERS
        .iter()
        .any(|(declared_by, declared)| *declared_by == shape && *declared == member_name)
}

/// The reader this service reads an ec2Query request with, answering an empty specification for
/// every required structure member the request states nothing under.
///
/// Every container reading hands the consumer another [`Specified`], so the rule reaches a
/// specification however deep the request writes it.
pub struct Specified<P> {
    /// The reader the framework would have read this position with.
    at: P,
}

impl<P: Position> Specified<P> {
    /// Read the position `at` this way.
    pub fn over(at: P) -> Self {
        Self { at }
    }
}

/// The reading of a specification the request stated no member of: a structure with no member
/// in it.
///
/// It answers the empty STRUCTURE and nothing else — every other reading is an error, because
/// nothing but a structure is ever read at this position: it is handed only to the consumer of
/// a member whose target is one.
struct EmptySpecification;

impl ShapeDeserializer for EmptySpecification {
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let _ = (schema, consumer);
        Ok(())
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let _ = (schema, consumer);
        Err(unread("list"))
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let _ = (schema, consumer);
        Err(unread("map"))
    }

    fn read_boolean(&mut self, _schema: &Schema) -> Result<bool, SerdeError> {
        Err(unread("boolean"))
    }

    fn read_byte(&mut self, _schema: &Schema) -> Result<i8, SerdeError> {
        Err(unread("byte"))
    }

    fn read_short(&mut self, _schema: &Schema) -> Result<i16, SerdeError> {
        Err(unread("short"))
    }

    fn read_integer(&mut self, _schema: &Schema) -> Result<i32, SerdeError> {
        Err(unread("integer"))
    }

    fn read_long(&mut self, _schema: &Schema) -> Result<i64, SerdeError> {
        Err(unread("long"))
    }

    fn read_float(&mut self, _schema: &Schema) -> Result<f32, SerdeError> {
        Err(unread("float"))
    }

    fn read_double(&mut self, _schema: &Schema) -> Result<f64, SerdeError> {
        Err(unread("double"))
    }

    fn read_big_integer(&mut self, _schema: &Schema) -> Result<BigInteger, SerdeError> {
        Err(unread("big integer"))
    }

    fn read_big_decimal(&mut self, _schema: &Schema) -> Result<BigDecimal, SerdeError> {
        Err(unread("big decimal"))
    }

    fn read_string(&mut self, _schema: &Schema) -> Result<String, SerdeError> {
        Err(unread("string"))
    }

    fn read_blob(&mut self, _schema: &Schema) -> Result<Blob, SerdeError> {
        Err(unread("blob"))
    }

    fn read_timestamp(&mut self, _schema: &Schema) -> Result<DateTime, SerdeError> {
        Err(unread("timestamp"))
    }

    fn read_document(&mut self, _schema: &Schema) -> Result<Document, SerdeError> {
        Err(unread("document"))
    }

    fn is_null(&self) -> bool {
        false
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        Ok(())
    }

    fn container_size(&self) -> Option<usize> {
        Some(0)
    }
}

/// The failure a reading other than the structure's own earns at that position.
fn unread(kind: &str) -> SerdeError {
    SerdeError::custom(format!(
        "a specification the request stated no member of carries no {kind} value"
    ))
}

impl<P: Position> ShapeDeserializer for Specified<P> {
    /// The one reading that is this service's own: once the wrapped reader has handed over
    /// every member the request stated, each recorded specification member it stated nothing
    /// under is handed over as the empty specification it put on the wire.
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        // Collected only where this shape HAS such a member, so a request this rule is not
        // about allocates nothing.
        let shape = schema.shape_id().shape_name().to_string();
        let mut specifications: Vec<&Schema> = schema
            .members()
            .iter()
            .filter(|member| is_a_served_empty_specification(&shape, member))
            .copied()
            .collect();
        self.at.reader().read_struct(schema, &mut |member, inner| {
            specifications.retain(|absent| absent.member_name() != member.member_name());
            consumer(member, &mut Specified::over(inner))
        })?;
        for member in specifications {
            consumer(member, &mut EmptySpecification)?;
        }
        Ok(())
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at
            .reader()
            .read_list(schema, &mut |inner| consumer(&mut Specified::over(inner)))
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at.reader().read_map(schema, &mut |key, inner| {
            consumer(key, &mut Specified::over(inner))
        })
    }

    fn read_boolean(&mut self, schema: &Schema) -> Result<bool, SerdeError> {
        self.at.reader().read_boolean(schema)
    }

    fn read_byte(&mut self, schema: &Schema) -> Result<i8, SerdeError> {
        self.at.reader().read_byte(schema)
    }

    fn read_short(&mut self, schema: &Schema) -> Result<i16, SerdeError> {
        self.at.reader().read_short(schema)
    }

    fn read_integer(&mut self, schema: &Schema) -> Result<i32, SerdeError> {
        self.at.reader().read_integer(schema)
    }

    fn read_long(&mut self, schema: &Schema) -> Result<i64, SerdeError> {
        self.at.reader().read_long(schema)
    }

    fn read_float(&mut self, schema: &Schema) -> Result<f32, SerdeError> {
        self.at.reader().read_float(schema)
    }

    fn read_double(&mut self, schema: &Schema) -> Result<f64, SerdeError> {
        self.at.reader().read_double(schema)
    }

    fn read_big_integer(&mut self, schema: &Schema) -> Result<BigInteger, SerdeError> {
        self.at.reader().read_big_integer(schema)
    }

    fn read_big_decimal(&mut self, schema: &Schema) -> Result<BigDecimal, SerdeError> {
        self.at.reader().read_big_decimal(schema)
    }

    fn read_string(&mut self, schema: &Schema) -> Result<String, SerdeError> {
        self.at.reader().read_string(schema)
    }

    fn read_blob(&mut self, schema: &Schema) -> Result<Blob, SerdeError> {
        self.at.reader().read_blob(schema)
    }

    fn read_timestamp(&mut self, schema: &Schema) -> Result<DateTime, SerdeError> {
        self.at.reader().read_timestamp(schema)
    }

    fn read_document(&mut self, schema: &Schema) -> Result<Document, SerdeError> {
        self.at.reader().read_document(schema)
    }

    fn is_null(&self) -> bool {
        self.at.asked().is_null()
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.at.reader().read_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.at.asked().container_size()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A RECORDED specification member is read as one the request states by stating nothing,
    /// and no other member of its operation is — whatever its own requiredness, and whatever
    /// kind it is.
    ///
    /// The rows are the members of the input shape that carries a recorded one
    /// (`smithy_query(query="operation",operation="ModifyVpnTunnelOptions")`: `TunnelOptions`
    /// is `@required` and targets a specification, while `VpnConnectionId` and
    /// `VpnTunnelOutsideIpAddress` are `@required` strings and `PreSharedKeyStorage` an
    /// optional one), plus an input shape of the same resource that carries a structure member
    /// NO recording serves empty
    /// (`smithy_query(query="operation",operation="CreateVpnConnection")`: `Options`, which is
    /// optional, beside a required string). That the recorded entries really are `@required`
    /// members with a structure target is held against the model itself by
    /// `tests/all/required_specification_members.rs`.
    #[test]
    fn only_a_recorded_specification_member_is_one_the_wire_states_by_stating_nothing() {
        // `(input schema, the shape it is, member, whether the member is a recorded empty
        // specification)`.
        let rows: [(&Schema, &str, &str, bool); 6] = [
            (
                crate::ops::types::MODIFY_VPN_TUNNEL_OPTIONS_INPUT_SCHEMA,
                "ModifyVpnTunnelOptionsRequest",
                "TunnelOptions",
                true,
            ),
            (
                crate::ops::types::MODIFY_VPN_TUNNEL_OPTIONS_INPUT_SCHEMA,
                "ModifyVpnTunnelOptionsRequest",
                "VpnConnectionId",
                false,
            ),
            (
                crate::ops::types::MODIFY_VPN_TUNNEL_OPTIONS_INPUT_SCHEMA,
                "ModifyVpnTunnelOptionsRequest",
                "VpnTunnelOutsideIpAddress",
                false,
            ),
            (
                crate::ops::types::MODIFY_VPN_TUNNEL_OPTIONS_INPUT_SCHEMA,
                "ModifyVpnTunnelOptionsRequest",
                "PreSharedKeyStorage",
                false,
            ),
            (
                crate::ops::types::CREATE_VPN_CONNECTION_INPUT_SCHEMA,
                "CreateVpnConnectionRequest",
                "Options",
                false,
            ),
            (
                crate::ops::types::CREATE_VPN_CONNECTION_INPUT_SCHEMA,
                "CreateVpnConnectionRequest",
                "CustomerGatewayId",
                false,
            ),
        ];

        for (input, shape, member_name, expected) in rows {
            assert_eq!(
                input.shape_id().shape_name(),
                shape,
                "case {member_name:?}: the input schema is the shape the row names"
            );
            let member = input
                .members()
                .iter()
                .find(|member| member.member_name() == Some(member_name))
                .unwrap_or_else(|| {
                    panic!("case {member_name:?}: the input shape declares that member")
                });
            let read = is_a_served_empty_specification(shape, member);
            assert_eq!(
                read, expected,
                "case {member_name:?}: expected is_a_served_empty_specification to answer \
                 {expected}, got {read}"
            );
        }
    }
}
