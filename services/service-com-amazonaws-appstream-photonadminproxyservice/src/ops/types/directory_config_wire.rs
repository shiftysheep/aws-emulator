// SPDX-License-Identifier: CC0-1.0

//! The `DirectoryConfig` every reader of a Directory Config object answers with, and the
//! service account it reports — the account NAME alone.
//!
//! WHY THIS MODULE EXISTS. `ServiceAccountCredentials` is one structure with two readings.
//! On INPUT it is the pair `CreateDirectoryConfig` and `UpdateDirectoryConfig` take, whose
//! `AccountPassword` the model declares `@required` and `@sensitive`: a create cannot state
//! the credentials without one, and the derive's own validating walk is what holds a request
//! to that. On OUTPUT it is what a read of the object reports, and a read reports only the
//! account NAME: the password is a credential the service is given and never hands back, so
//! the member is ABSENT from the answer rather than present and empty or masked.
//!
//! `#[smithy_macros::smithy(shape = ...)]` admits exactly the model's member list for a
//! shape and writes every one of them, so one derive cannot serve both readings. The input
//! keeps the derived structure (`super::shared_types::ServiceAccountCredentials`) with its
//! constraints intact; the read-back projection is this module, which emits for
//! `DirectoryConfig` the same items the derive emits — one member schema per member (index =
//! its position in the model's member list), the struct `SCHEMA` naming them in that order,
//! the `DIRECTORY_CONFIG_SCHEMA` static and the `SerializableStruct`/`DeserializableStruct`
//! pair — with the credentials member carrying [`ReportedServiceAccountCredentials`], whose
//! one member is the account name. It is the same arrangement [`super::stack_wire`] and
//! [`super::theme_wire`] make for the members their shapes report beyond the derive.
//!
//! Every member keeps the index and the wire name the model gives it (the order
//! `smithy_query(query="shape", shape="DirectoryConfig")` lists them in), so a model refresh
//! only has to put the derive back once the model expresses the asymmetry.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reason the derive's own output would be inert
//! here: the constraint traits (the validating walk runs on operation INPUTS only, and this
//! structure is output-only), the `@http` chain and `@jsonName` (no member here declares one:
//! each one's wire name IS its member name).
//!
//! Nothing here decides a VALUE: every member is written from what the stored Directory
//! Config object holds (`crate::state::DirectoryConfigRecord::to_directory_config`).

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::DeserializableStruct;
use ::aws_smithy_types::DateTime;

use super::CertificateBasedAuthProperties;

/// The service account a READ of a Directory Config object reports: the account name, and
/// nothing else.
///
/// `ServiceAccountCredentials` as the model declares it carries an `AccountPassword` too,
/// which is what the two writes take; a read never reports it, so this projection has no
/// field for it to be written from.
#[derive(Debug, Clone, Default)]
pub struct ReportedServiceAccountCredentials {
    pub account_name: String,
}

impl ReportedServiceAccountCredentials {
    /// `ServiceAccountCredentials$AccountName`, at the index the model's member list gives
    /// it.
    pub const M_ACCOUNT_NAME: Schema = Schema::new_member(
        ShapeId::from_static(
            "com.amazonaws.appstream#ServiceAccountCredentials$AccountName",
            "com.amazonaws.appstream",
            "AccountName",
        ),
        ShapeType::String,
        "AccountName",
        0,
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.appstream#ServiceAccountCredentials",
            "com.amazonaws.appstream",
            "ServiceAccountCredentials",
        ),
        ShapeType::Structure,
        &[&Self::M_ACCOUNT_NAME],
    );

    /// The account reported for the credentials a write stated, dropping the password the
    /// read does not answer.
    pub fn of(credentials: &super::ServiceAccountCredentials) -> Self {
        Self {
            account_name: credentials.account_name.clone(),
        }
    }
}

impl SerializableStruct for ReportedServiceAccountCredentials {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_ACCOUNT_NAME, self.account_name.as_str())?;
        Ok(())
    }
}

impl DeserializableStruct for ReportedServiceAccountCredentials {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut account_name: Option<String> = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            if member.member_index() == Some(0) {
                account_name = Some(d.read_string(&Self::M_ACCOUNT_NAME)?);
            }
            Ok(())
        })?;
        Ok(Self {
            account_name: account_name
                .ok_or_else(|| ::aws_smithy_schema_server::missing_member("AccountName"))?,
        })
    }
}

/// A Directory Config object, as every operation that reports one answers it.
#[derive(Debug, Clone, Default)]
pub struct DirectoryConfig {
    pub directory_name: String,
    pub organizational_unit_distinguished_names: Option<Vec<String>>,
    pub service_account_credentials: Option<ReportedServiceAccountCredentials>,
    pub created_time: Option<DateTime>,
    pub certificate_based_auth_properties: Option<CertificateBasedAuthProperties>,
}

/// One member of this shape: its shape id in the service's own namespace, its shape type, its
/// wire name and its index in the model's member list — the member schema the derive would
/// emit for it.
macro_rules! modelled_member {
    ($wire:literal, $shape_type:expr, $index:literal) => {
        Schema::new_member(
            ShapeId::from_static(
                concat!("com.amazonaws.appstream#DirectoryConfig$", $wire),
                "com.amazonaws.appstream",
                $wire,
            ),
            $shape_type,
            $wire,
            $index,
        )
    };
}

impl DirectoryConfig {
    pub const M_DIRECTORY_NAME: Schema = modelled_member!("DirectoryName", ShapeType::String, 0);
    pub const M_ORGANIZATIONAL_UNIT_DISTINGUISHED_NAMES: Schema =
        modelled_member!("OrganizationalUnitDistinguishedNames", ShapeType::List, 1);
    pub const M_SERVICE_ACCOUNT_CREDENTIALS: Schema =
        modelled_member!("ServiceAccountCredentials", ShapeType::Structure, 2);
    pub const M_CREATED_TIME: Schema = modelled_member!("CreatedTime", ShapeType::Timestamp, 3);
    pub const M_CERTIFICATE_BASED_AUTH_PROPERTIES: Schema =
        modelled_member!("CertificateBasedAuthProperties", ShapeType::Structure, 4);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.appstream#DirectoryConfig",
            "com.amazonaws.appstream",
            "DirectoryConfig",
        ),
        ShapeType::Structure,
        &[
            &Self::M_DIRECTORY_NAME,
            &Self::M_ORGANIZATIONAL_UNIT_DISTINGUISHED_NAMES,
            &Self::M_SERVICE_ACCOUNT_CREDENTIALS,
            &Self::M_CREATED_TIME,
            &Self::M_CERTIFICATE_BASED_AUTH_PROPERTIES,
        ],
    );
}

pub static DIRECTORY_CONFIG_SCHEMA: &Schema = &DirectoryConfig::SCHEMA;

impl SerializableStruct for DirectoryConfig {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_DIRECTORY_NAME, self.directory_name.as_str())?;
        if let Some(value) = self.organizational_unit_distinguished_names.as_ref() {
            s.write_list(
                &Self::M_ORGANIZATIONAL_UNIT_DISTINGUISHED_NAMES,
                &|element| {
                    for name in value.iter() {
                        element.write_string(
                            &Self::M_ORGANIZATIONAL_UNIT_DISTINGUISHED_NAMES,
                            name.as_str(),
                        )?;
                    }
                    Ok(())
                },
            )?;
        }
        if let Some(value) = self.service_account_credentials.as_ref() {
            s.write_struct(&Self::M_SERVICE_ACCOUNT_CREDENTIALS, value)?;
        }
        if let Some(value) = self.created_time.as_ref() {
            s.write_timestamp(&Self::M_CREATED_TIME, value)?;
        }
        if let Some(value) = self.certificate_based_auth_properties.as_ref() {
            s.write_struct(&Self::M_CERTIFICATE_BASED_AUTH_PROPERTIES, value)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for DirectoryConfig {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut config = Self::default();
        let mut directory_name: Option<String> = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => directory_name = Some(d.read_string(&Self::M_DIRECTORY_NAME)?),
                Some(1) => {
                    let mut names: Vec<String> = Vec::new();
                    d.read_list(
                        &Self::M_ORGANIZATIONAL_UNIT_DISTINGUISHED_NAMES,
                        &mut |element| {
                            names.push(element.read_string(
                                &Self::M_ORGANIZATIONAL_UNIT_DISTINGUISHED_NAMES,
                            )?);
                            Ok(())
                        },
                    )?;
                    config.organizational_unit_distinguished_names = Some(names);
                }
                Some(2) => {
                    config.service_account_credentials =
                        Some(ReportedServiceAccountCredentials::deserialize(d)?);
                }
                Some(3) => config.created_time = Some(d.read_timestamp(&Self::M_CREATED_TIME)?),
                Some(4) => {
                    config.certificate_based_auth_properties =
                        Some(CertificateBasedAuthProperties::deserialize(d)?);
                }
                _ => {}
            }
            Ok(())
        })?;
        config.directory_name = directory_name
            .ok_or_else(|| ::aws_smithy_schema_server::missing_member("DirectoryName"))?;
        Ok(config)
    }
}
