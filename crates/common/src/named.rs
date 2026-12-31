//! Accounts, apps and APIs as people read of them: by their current name.

use crate::{ClientId, Handle, ResourceId, UserId};
use serde::{Serialize, Serializer, ser::SerializeMap};
use std::fmt;

/// What a [`Named`] names, by the type of its ID.
pub trait Nameable: Serialize + Sync + 'static {
    /// The type of its name.
    type Name: Clone + fmt::Debug + fmt::Display + Eq + Serialize + Sync;
    /// What comes before its name wherever people read it, e.g. `@`.
    const PREFIX: &'static str;
    /// What it reads as once deleted.
    const DELETED: &'static str;
    /// The keys of its ID and its name in JSON that holds both.
    const KEYS: [&'static str; 2];
}

impl Nameable for UserId {
    type Name = Handle;
    const PREFIX: &'static str = "@";
    const DELETED: &'static str = "Deleted account";
    const KEYS: [&'static str; 2] = ["user_id", "handle"];
}

impl Nameable for ClientId {
    type Name = String;
    const PREFIX: &'static str = "";
    const DELETED: &'static str = "Deleted client";
    const KEYS: [&'static str; 2] = ["client_id", "client_name"];
}

impl Nameable for ResourceId {
    type Name = String;
    const PREFIX: &'static str = "";
    const DELETED: &'static str = "Deleted API";
    const KEYS: [&'static str; 2] = ["resource_id", "resource_name"];
}

/// An account, by its current handle.
pub type AccountRef = Named<UserId>;
/// An app, by its current name.
pub type ClientRef = Named<ClientId>;
/// An API, by its current name.
pub type ApiRef = Named<ResourceId>;

/// Something of ID `I` with its current name: an [`AccountRef`], a [`ClientRef`]
/// or an [`ApiRef`]. It displays as people read it, e.g. `@alice` or `Notes`,
/// and serializes as its ID. A query selects it as
/// `ROW(id, name) AS "client: ClientRef"`: selecting anything else, such as the
/// ID alone, compiles, and is an error when the query runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named<I: Nameable> {
    /// Its ID.
    pub id: I,
    /// Its current name, or `None` once it is deleted.
    pub name: Option<I::Name>,
}

impl<I: Nameable> Named<I> {
    /// Writes its name alone, or `null` once deleted or without one to name: a
    /// field's `serialize_with`.
    ///
    /// # Errors
    ///
    /// Returns the serializer's error.
    pub(crate) fn name_only<'a, T, S: Serializer>(
        named: &'a T,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        Option<&'a Self>: From<&'a T>,
    {
        Option::<&Self>::from(named)
            .and_then(|named| named.name.as_ref())
            .serialize(serializer)
    }

    /// Writes its ID and, unless it is deleted, its name, under its
    /// [`Nameable::KEYS`], or nothing without one to name: a flattened field's
    /// `serialize_with`.
    ///
    /// # Errors
    ///
    /// Returns the serializer's error.
    pub(crate) fn with_name<'a, T, S: Serializer>(
        named: &'a T,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        Option<&'a Self>: From<&'a T>,
    {
        let mut map = serializer.serialize_map(None)?;
        if let Some(named) = Option::<&Self>::from(named) {
            let [id, name] = I::KEYS;
            map.serialize_entry(id, &named.id)?;
            if let Some(current) = &named.name {
                map.serialize_entry(name, current)?;
            }
        }
        map.end()
    }
}

impl<I: Nameable> fmt::Display for Named<I> {
    /// Its current name as people read it, e.g. `@alice`, or that it was deleted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.name {
            Some(name) => write!(f, "{}{name}", I::PREFIX),
            None => f.write_str(I::DELETED),
        }
    }
}

impl<I: Nameable> Serialize for Named<I> {
    /// Writes its ID.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.id.serialize(serializer)
    }
}

/// Decoding from the record `ROW(id, name)`.
#[cfg(feature = "sqlx")]
mod sqlx_impls {
    use super::{Nameable, Named};
    use sqlx::{
        Decode, Postgres, Type, ValueRef,
        error::BoxDynError,
        postgres::{PgHasArrayType, PgTypeInfo, PgValueRef},
    };

    /// The record's columns.
    type Columns<I> = (I, Option<<I as Nameable>::Name>);

    impl<I: Nameable> Type<Postgres> for Named<I> {
        /// Read as a `RECORD`.
        fn type_info() -> PgTypeInfo {
            Columns::<I>::type_info()
        }
    }

    impl<I: Nameable> PgHasArrayType for Named<I> {
        /// Read as a `RECORD[]`.
        fn array_type_info() -> PgTypeInfo {
            Columns::<I>::array_type_info()
        }
    }

    impl<'r, I> Decode<'r, Postgres> for Named<I>
    where
        I: Nameable + Type<Postgres> + for<'a> Decode<'a, Postgres>,
        I::Name: Type<Postgres> + for<'a> Decode<'a, Postgres> + 'r,
    {
        /// Decodes the ID, then the name. Anything but a record of two fields is an
        /// error.
        fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
            let selected = value.type_info().into_owned();
            let two_fields = value.as_bytes()?.starts_with(&2_u32.to_be_bytes());
            if selected != Self::type_info() || !two_fields {
                return Err(format!("{selected} isn't a record of an ID and a name").into());
            }
            let (id, name) = Columns::<I>::decode(value)?;
            Ok(Self { id, name })
        }
    }
}
