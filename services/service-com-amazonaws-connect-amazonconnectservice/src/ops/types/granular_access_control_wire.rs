// SPDX-License-Identifier: CC0-1.0

//! The granular access control a security profile carries, with the schema and the codec the
//! WIRE needs for a sub-structure the on-disk model does not declare.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives a structure's
//! `Schema`, its serializer and its deserializer from the model's member list and admits
//! EXACTLY that list: a Rust field with no member behind it does not compile, so a member the
//! service really reports and the on-disk snapshot omits cannot be declared through the derive
//! at all. `smithy_query(query="shape",shape="GranularAccessControlConfiguration")` lists ONE
//! member here, `DataTableAccessControlConfiguration`, while a recorded read of a security
//! profile also carries the DATA-CLASSIFICATION sub-structure, so the two items below emit by
//! hand what the derive would emit — one `M_<MEMBER>` schema per member (index = that member's
//! position in the member list), a `SCHEMA` naming them in that order, and the
//! `SerializableStruct`/`DeserializableStruct` pair — over a member list the extra member is
//! appended to.
//!
//! The model's own member keeps the index the model gives it, and the member the model does not
//! declare is appended LAST, with its shape id in a namespace of its own, so it can neither
//! claim to be modelled nor collide with a member a later model refresh may declare: that
//! refresh only has to move it into place and put the derive back.
//!
//! DELIBERATELY ABSENT, for the reason the derive's own output would be inert here too: the
//! constraint traits (the validating walk runs over operation INPUTS, and neither structure
//! below declares a constraint), the `@http` chain (baked on only for an operation's input) and
//! `@jsonName` (each member's wire name IS its Smithy member name).

// The module is DECLARED from `src/ops/types_local/mod.rs` — a model update rewrites the
// `@generated` `types/mod.rs` listing only the modules the generator rendered, which drops a
// hand-written module's `mod` line — so the shape this one targets is reached by its own path
// rather than through `super`, which is that declaring module.
use crate::ops::types::DataTableAccessControlConfiguration;

/// The granular access control configuration of a security profile: which data tables the
/// profile reaches ([`DataTableAccessControlConfiguration`], the member the model declares) and
/// which data classifications it is allowed ([`DataClassificationAccessControlConfiguration`],
/// the member a recorded read carries and the on-disk model omits — see this module's note).
///
/// Every security profile carries this structure: the service applies its own defaults to a
/// profile created without one ([`crate::state::applied_granular_access_control`]), so a read
/// reports the configuration in force rather than leaving a caller to guess whether granular
/// access control is configured at all.
#[derive(Debug, Clone, Default)]
pub struct GranularAccessControlConfiguration {
    /// `DataTableAccessControlConfiguration`, the member the model declares.
    pub data_table_access_control_configuration: Option<DataTableAccessControlConfiguration>,
    /// `DataClassificationAccessControlConfiguration`, the member the wire carries and the
    /// on-disk model omits.
    pub data_classification_access_control_configuration:
        Option<DataClassificationAccessControlConfiguration>,
}

#[allow(non_upper_case_globals)]
impl GranularAccessControlConfiguration {
    /// `DataTableAccessControlConfiguration`: the member the model declares, at the index the
    /// model gives it.
    pub const M_DATA_TABLE: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.connect#GranularAccessControlConfiguration$DataTableAccessControlConfiguration",
            "com.amazonaws.connect",
            "DataTableAccessControlConfiguration",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        "DataTableAccessControlConfiguration",
        0,
    );

    /// `DataClassificationAccessControlConfiguration`: the member the on-disk model does not
    /// declare, appended last with its shape id in the recorded namespace.
    pub const M_DATA_CLASSIFICATION: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.connect.recorded#GranularAccessControlConfiguration$DataClassificationAccessControlConfiguration",
                RECORDED_NAMESPACE,
                "DataClassificationAccessControlConfiguration",
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            "DataClassificationAccessControlConfiguration",
            1,
        );

    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.connect#GranularAccessControlConfiguration",
            "com.amazonaws.connect",
            "GranularAccessControlConfiguration",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[&Self::M_DATA_TABLE, &Self::M_DATA_CLASSIFICATION],
    );
}

pub static GRANULAR_ACCESS_CONTROL_CONFIGURATION_SCHEMA: &::aws_smithy_schema::Schema =
    &GranularAccessControlConfiguration::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for GranularAccessControlConfiguration {
    fn serialize_members(
        &self,
        s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        if let Some(value) = self.data_table_access_control_configuration.as_ref() {
            s.write_struct(&Self::M_DATA_TABLE, value)?;
        }
        if let Some(value) = self.data_classification_access_control_configuration.as_ref() {
            s.write_struct(&Self::M_DATA_CLASSIFICATION, value)?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for GranularAccessControlConfiguration {
    fn deserialize(
        d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut data_table_access_control_configuration = None;
        let mut data_classification_access_control_configuration = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    data_table_access_control_configuration = Some(
                        <DataTableAccessControlConfiguration
                            as ::aws_smithy_schema_server::DeserializableStruct>::deserialize(d)?,
                    );
                }
                Some(1) => {
                    data_classification_access_control_configuration = Some(
                        <DataClassificationAccessControlConfiguration
                            as ::aws_smithy_schema_server::DeserializableStruct>::deserialize(d)?,
                    );
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            data_table_access_control_configuration,
            data_classification_access_control_configuration,
        })
    }
}

/// The namespace the shape ids of what the WIRE carries and the on-disk model does not declare
/// sit in, so nothing below can claim to be modelled or collide with a member or shape a later
/// model refresh declares.
const RECORDED_NAMESPACE: &str = "com.amazonaws.connect.recorded";

/// The data classifications a security profile is allowed: a structure the wire carries and the
/// on-disk model declares no shape for at all (see this module's note), whose one member lists
/// the classifications.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataClassificationAccessControlConfiguration {
    /// `AllowedDataClassifications`: the classifications the profile is allowed, which a
    /// profile the service applied its defaults to carries none of.
    pub allowed_data_classifications: Option<Vec<String>>,
}

#[allow(non_upper_case_globals)]
impl DataClassificationAccessControlConfiguration {
    pub const M_ALLOWED_DATA_CLASSIFICATIONS: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.connect.recorded#DataClassificationAccessControlConfiguration$AllowedDataClassifications",
                RECORDED_NAMESPACE,
                "AllowedDataClassifications",
            ),
            ::aws_smithy_schema::ShapeType::List,
            "AllowedDataClassifications",
            0,
        );

    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.connect.recorded#DataClassificationAccessControlConfiguration",
            RECORDED_NAMESPACE,
            "DataClassificationAccessControlConfiguration",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[&Self::M_ALLOWED_DATA_CLASSIFICATIONS],
    );
}

pub static DATA_CLASSIFICATION_ACCESS_CONTROL_CONFIGURATION_SCHEMA:
    &::aws_smithy_schema::Schema = &DataClassificationAccessControlConfiguration::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct
    for DataClassificationAccessControlConfiguration
{
    fn serialize_members(
        &self,
        s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        if let Some(values) = self.allowed_data_classifications.as_ref() {
            s.write_list(&Self::M_ALLOWED_DATA_CLASSIFICATIONS, &|list| {
                for value in values {
                    list.write_string(&Self::M_ALLOWED_DATA_CLASSIFICATIONS, value.as_str())?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct
    for DataClassificationAccessControlConfiguration
{
    fn deserialize(
        d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut allowed_data_classifications = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            if member.member_index() == Some(0) {
                let mut values: Vec<String> = Vec::new();
                d.read_list(&Self::M_ALLOWED_DATA_CLASSIFICATIONS, &mut |element| {
                    values.push(element.read_string(&Self::M_ALLOWED_DATA_CLASSIFICATIONS)?);
                    Ok(())
                })?;
                allowed_data_classifications = Some(values);
            }
            Ok(())
        })?;
        Ok(Self {
            allowed_data_classifications,
        })
    }
}
