use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::panic::Location;
use std::sync::Arc;

use crate::GlobalElementId;

/// An owned, canonical, code-free key for one dynamic authored child.
///
/// Equality compares the complete canonical representation. The stable fingerprint is only an
/// identity accelerator and diagnostic summary; equal fingerprints never make unequal keys equal.
#[derive(Clone)]
pub struct ElementKey {
    canonical: Arc<[u8]>,
    fingerprint: u64,
}

impl ElementKey {
    /// Construct a downstream key from an explicit stable namespace and byte representation.
    ///
    /// The namespace should identify the key schema, not one key instance. Callers are responsible
    /// for keeping both the namespace and encoded bytes stable across process restarts and releases
    /// where authored child identity is expected to persist.
    #[must_use]
    pub fn from_stable_bytes(namespace: impl AsRef<str>, bytes: impl AsRef<[u8]>) -> Self {
        let namespace = namespace.as_ref().as_bytes();
        let bytes = bytes.as_ref();
        let mut canonical = Vec::with_capacity(
            1_usize
                .saturating_add(8)
                .saturating_add(namespace.len())
                .saturating_add(8)
                .saturating_add(bytes.len()),
        );
        canonical.push(0xf0);
        push_len(&mut canonical, namespace.len());
        canonical.extend_from_slice(namespace);
        push_len(&mut canonical, bytes.len());
        canonical.extend_from_slice(bytes);
        Self::from_canonical(canonical)
    }

    /// Return the stable, non-value diagnostic fingerprint for this key.
    #[must_use]
    pub const fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    fn from_tagged_bytes(tag: u8, bytes: &[u8]) -> Self {
        let mut canonical = Vec::with_capacity(1_usize.saturating_add(bytes.len()));
        canonical.push(tag);
        canonical.extend_from_slice(bytes);
        Self::from_canonical(canonical)
    }

    fn from_string(value: &str) -> Self {
        let bytes = value.as_bytes();
        let mut canonical =
            Vec::with_capacity(1_usize.saturating_add(8).saturating_add(bytes.len()));
        canonical.push(0x20);
        push_len(&mut canonical, bytes.len());
        canonical.extend_from_slice(bytes);
        Self::from_canonical(canonical)
    }

    fn from_tuple(parts: &[Self]) -> Self {
        let payload_len = parts.iter().fold(0_usize, |total, part| {
            total.saturating_add(8).saturating_add(part.canonical.len())
        });
        let mut canonical =
            Vec::with_capacity(1_usize.saturating_add(8).saturating_add(payload_len));
        canonical.push(0x30);
        push_len(&mut canonical, parts.len());
        for part in parts {
            push_len(&mut canonical, part.canonical.len());
            canonical.extend_from_slice(&part.canonical);
        }
        Self::from_canonical(canonical)
    }

    fn from_canonical(canonical: Vec<u8>) -> Self {
        let fingerprint = stable_fingerprint(&canonical);
        Self {
            canonical: Arc::from(canonical),
            fingerprint,
        }
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            canonical,
            fingerprint: _,
        } = self;
        let _: &Arc<[u8]> = canonical;
        true
    }

    #[cfg(test)]
    pub(crate) fn with_fingerprint_for_test(mut self, fingerprint: u64) -> Self {
        self.fingerprint = fingerprint;
        self
    }
}

impl PartialEq for ElementKey {
    fn eq(&self, other: &Self) -> bool {
        self.canonical == other.canonical
    }
}

impl Eq for ElementKey {}

impl Hash for ElementKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.canonical.hash(state);
    }
}

impl fmt::Debug for ElementKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ElementKey")
            .field("fingerprint", &format_args!("{:#018x}", self.fingerprint))
            .finish_non_exhaustive()
    }
}

mod sealed {
    pub trait Sealed {}
}

/// A sealed source that lowers into one canonical [`ElementKey`].
///
/// Supported sources are `ElementKey`, scalar integers, booleans, characters, strings, and tuples
/// of supported sources. Downstream domain types use [`ElementKey::from_stable_bytes`] explicitly.
pub trait IntoElementKey: sealed::Sealed {
    fn into_element_key(self) -> ElementKey;
}

impl sealed::Sealed for ElementKey {}

impl IntoElementKey for ElementKey {
    fn into_element_key(self) -> ElementKey {
        self
    }
}

impl sealed::Sealed for &ElementKey {}

impl IntoElementKey for &ElementKey {
    fn into_element_key(self) -> ElementKey {
        self.clone()
    }
}

impl sealed::Sealed for bool {}

impl IntoElementKey for bool {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_tagged_bytes(0x01, &[u8::from(self)])
    }
}

impl sealed::Sealed for char {}

impl IntoElementKey for char {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_tagged_bytes(0x02, &u32::from(self).to_le_bytes())
    }
}

macro_rules! impl_integer_key {
    ($type:ty, $tag:expr) => {
        impl sealed::Sealed for $type {}

        impl IntoElementKey for $type {
            fn into_element_key(self) -> ElementKey {
                ElementKey::from_tagged_bytes($tag, &self.to_le_bytes())
            }
        }
    };
}

impl_integer_key!(u8, 0x03);
impl_integer_key!(u16, 0x04);
impl_integer_key!(u32, 0x05);
impl_integer_key!(u64, 0x06);
impl_integer_key!(u128, 0x07);
impl_integer_key!(i8, 0x08);
impl_integer_key!(i16, 0x09);
impl_integer_key!(i32, 0x0a);
impl_integer_key!(i64, 0x0b);
impl_integer_key!(i128, 0x0c);

impl sealed::Sealed for usize {}

impl IntoElementKey for usize {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_tagged_bytes(0x0d, &(self as u64).to_le_bytes())
    }
}

impl sealed::Sealed for isize {}

impl IntoElementKey for isize {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_tagged_bytes(0x0e, &(self as i64).to_le_bytes())
    }
}

impl sealed::Sealed for String {}

impl IntoElementKey for String {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_string(&self)
    }
}

impl sealed::Sealed for &str {}

impl IntoElementKey for &str {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_string(self)
    }
}

impl sealed::Sealed for Arc<str> {}

impl IntoElementKey for Arc<str> {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_string(&self)
    }
}

impl sealed::Sealed for &Arc<str> {}

impl IntoElementKey for &Arc<str> {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_string(self)
    }
}

impl sealed::Sealed for Cow<'_, str> {}

impl IntoElementKey for Cow<'_, str> {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_string(&self)
    }
}

macro_rules! impl_tuple_key {
    ($($name:ident),+ $(,)?) => {
        impl<$($name),+> sealed::Sealed for ($($name,)+)
        where
            $($name: IntoElementKey,)+
        {}

        impl<$($name),+> IntoElementKey for ($($name,)+)
        where
            $($name: IntoElementKey,)+
        {
            #[allow(non_snake_case)]
            fn into_element_key(self) -> ElementKey {
                let ($($name,)+) = self;
                ElementKey::from_tuple(&[$($name.into_element_key(),)+])
            }
        }
    };
}

impl_tuple_key!(A);
impl_tuple_key!(A, B);
impl_tuple_key!(A, B, C);
impl_tuple_key!(A, B, C, D);
impl_tuple_key!(A, B, C, D, E);
impl_tuple_key!(A, B, C, D, E, F);
impl_tuple_key!(A, B, C, D, E, F, G);
impl_tuple_key!(A, B, C, D, E, F, G, H);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanonicalElementKeyIdentity {
    parent: GlobalElementId,
    file: Arc<str>,
    line: u32,
    column: u32,
    key: ElementKey,
}

impl CanonicalElementKeyIdentity {
    pub(crate) fn new(
        parent: GlobalElementId,
        callsite: &'static Location<'static>,
        key: ElementKey,
    ) -> Self {
        Self {
            parent,
            file: Arc::from(callsite.file()),
            line: callsite.line(),
            column: callsite.column(),
            key,
        }
    }

    pub(crate) fn key(&self) -> &ElementKey {
        &self.key
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            parent: _,
            file,
            line: _,
            column: _,
            key,
        } = self;
        let _: &Arc<str> = file;
        key.retained_product_is_code_free()
    }
}

fn push_len(output: &mut Vec<u8>, len: usize) {
    output.extend_from_slice(&(len as u64).to_le_bytes());
}

fn stable_fingerprint(bytes: &[u8]) -> u64 {
    let digest = blake3::hash(bytes);
    let mut fingerprint = [0_u8; 8];
    fingerprint.copy_from_slice(&digest.as_bytes()[..8]);
    u64::from_le_bytes(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_keys_preserve_type_and_tuple_boundaries() {
        assert_ne!(1_u8.into_element_key(), 1_u16.into_element_key());
        assert_ne!(1_u8.into_element_key(), (1_u8,).into_element_key());
        assert_ne!("ab".into_element_key(), ('a', 'b').into_element_key());
        assert_ne!(
            ("a", "bc").into_element_key(),
            ("ab", "c").into_element_key()
        );
    }

    #[test]
    fn exact_equality_does_not_trust_the_fingerprint() {
        let first = ElementKey::from_stable_bytes("tests.key", [1]).with_fingerprint_for_test(7);
        let same = ElementKey::from_stable_bytes("tests.key", [1]).with_fingerprint_for_test(11);
        let other = ElementKey::from_stable_bytes("tests.key", [2]).with_fingerprint_for_test(7);

        assert_eq!(first, same);
        assert_ne!(first, other);
    }

    #[test]
    fn debug_output_exposes_only_the_fingerprint() {
        let key = ElementKey::from_stable_bytes("tests.secret", b"secret-value");
        let debug = format!("{key:?}");

        assert!(debug.contains("fingerprint"));
        assert!(!debug.contains("secret-value"));
        assert!(!debug.contains("tests.secret"));
    }
}
