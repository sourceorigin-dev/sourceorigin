//! Accounts, apps and APIs as people read of them: by their current name.

use crate::{ClientId, Handle, ResourceId, UserId};
use serde::{Serialize, Serializer};
use std::fmt;

/// What a [`Named`] names, by the type of its ID.
pub trait Nameable: Serialize + Sync + 'static {
    /// The type of its name.
    type Name: Clone + fmt::Debug + fmt::Display + Eq + Serialize + Sync;
    /// What comes before its name wherever people read it, e.g. `@`.
    const PREFIX: &'static str;
    /// What it reads as once deleted.
    const DELETED: &'static str;
}

impl Nameable for UserId {
    type Name = Handle;
    const PREFIX: &'static str = "@";
    const DELETED: &'static str = "Deleted account";
}

impl Nameable for ClientId {
    type Name = String;
    const PREFIX: &'static str = "";
    const DELETED: &'static str = "Deleted client";
}

impl Nameable for ResourceId {
    type Name = String;
    const PREFIX: &'static str = "";
    const DELETED: &'static str = "Deleted API";
}

/// An account, by its current handle.
pub type AccountRef = Named<UserId>;
/// An app, by its current name.
pub type ClientRef = Named<ClientId>;
/// An API, by its current name.
pub type ApiRef = Named<ResourceId>;

/// Something of ID `I` with its current name: an [`AccountRef`], a [`ClientRef`]
/// or an [`ApiRef`]. It displays as people read it, e.g. `@alice` or `Notes`.
/// A query selects it as `ROW(id, name) AS "client: ClientRef"`: selecting
/// anything else, such as the ID alone, compiles, and is an error when the query
/// runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Named<I: Nameable> {
    /// Its ID.
    pub id: I,
    /// Its current name, or `None` once it is deleted.
    pub name: Option<I::Name>,
}

impl<I: Nameable> Named<I> {
    /// Whether it is deleted, or there is none to name: a field's
    /// `skip_serializing_if`.
    pub fn is_unnamed<'a, T>(named: &'a T) -> bool
    where
        Option<&'a Self>: From<&'a T>,
    {
        Option::<&Self>::from(named).is_none_or(|named| named.name.is_none())
    }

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
}

impl<I: Nameable + fmt::Display> Named<I> {
    /// Its ID, to show beside its name, or `None` when its ID is its name, as for
    /// an app registered without one.
    #[must_use]
    pub fn id_beside_name(&self) -> Option<&I> {
        Some(&self.id).filter(|id| id.to_string() != self.to_string())
    }

    /// Its name with its ID, which commands take and which tells apart two of the
    /// same name, e.g. `Notes (c_notes)`, or its ID once when that is its name.
    #[must_use]
    pub fn name_and_id(&self) -> String {
        match self.id_beside_name() {
            Some(id) => format!("{self} ({id})"),
            None => self.to_string(),
        }
    }

    /// Its current name as people read it, or its ID once deleted.
    #[must_use]
    pub fn name_or_id(&self) -> String {
        match self.name {
            Some(_) => self.to_string(),
            None => self.id.to_string(),
        }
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
