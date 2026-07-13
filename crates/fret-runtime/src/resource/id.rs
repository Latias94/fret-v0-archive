use std::fmt;
use std::marker::PhantomData;

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const FIXED_ID_BYTES: usize = 16;
const FIXED_ID_HEX_LEN: usize = FIXED_ID_BYTES * 2;

trait FixedId: Sized {
    const NAME: &'static str;

    fn from_bytes(bytes: [u8; FIXED_ID_BYTES]) -> Self;
}

struct FixedIdVisitor<T>(PhantomData<fn() -> T>);

impl<T> FixedIdVisitor<T> {
    const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<'de, T: FixedId> Visitor<'de> for FixedIdVisitor<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "a canonical {FIXED_ID_HEX_LEN}-digit hexadecimal {}",
            T::NAME
        )
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        parse_fixed_id(value)
            .map(T::from_bytes)
            .ok_or_else(|| E::custom(format_args!("invalid {}: {value:?}", T::NAME)))
    }
}

fn parse_fixed_id(value: &str) -> Option<[u8; FIXED_ID_BYTES]> {
    let source = value.as_bytes();
    if source.len() != FIXED_ID_HEX_LEN {
        return None;
    }

    let mut bytes = [0; FIXED_ID_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        let high = decode_hex(source[index * 2])?;
        let low = decode_hex(source[index * 2 + 1])?;
        *byte = (high << 4) | low;
    }
    Some(bytes)
}

const fn decode_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn write_fixed_id(bytes: &[u8; FIXED_ID_BYTES], formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    for byte in bytes {
        write!(formatter, "{byte:02x}")?;
    }
    Ok(())
}

macro_rules! define_fixed_id {
    ($(#[$meta:meta])* $visibility:vis struct $name:ident, $label:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        $visibility struct $name([u8; FIXED_ID_BYTES]);

        impl $name {
            pub const fn from_u128(value: u128) -> Self {
                Self(value.to_be_bytes())
            }

            pub const fn from_bytes(bytes: [u8; FIXED_ID_BYTES]) -> Self {
                Self(bytes)
            }

            pub const fn as_bytes(&self) -> &[u8; FIXED_ID_BYTES] {
                &self.0
            }

            pub const fn to_bytes(self) -> [u8; FIXED_ID_BYTES] {
                self.0
            }

            pub const fn as_u128(self) -> u128 {
                u128::from_be_bytes(self.0)
            }

            pub const fn is_nil(self) -> bool {
                self.as_u128() == 0
            }
        }

        impl FixedId for $name {
            const NAME: &'static str = $label;

            fn from_bytes(bytes: [u8; FIXED_ID_BYTES]) -> Self {
                Self::from_bytes(bytes)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(concat!(stringify!($name), "("))?;
                write_fixed_id(&self.0, formatter)?;
                formatter.write_str(")")
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_fixed_id(&self.0, formatter)
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                deserializer.deserialize_str(FixedIdVisitor::<Self>::new())
            }
        }
    };
}

define_fixed_id!(
    /// Stable identity for one Resource declaration across scopes and code epochs.
    pub struct ResourceId,
    "resource ID"
);

define_fixed_id!(
    /// Stable code-free key for one Resource scope across a structural rebuild.
    pub struct ScopeKey,
    "scope key"
);

impl ScopeKey {
    /// Reserved stable key for the sole application scope.
    pub const APP: Self = Self::from_u128(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_ids_have_canonical_debug_and_serde_forms() {
        let resource = ResourceId::from_u128(0x12ab);

        assert!(!resource.is_nil());
        assert!(ResourceId::from_u128(0).is_nil());
        assert_eq!(
            format!("{resource:?}"),
            "ResourceId(000000000000000000000000000012ab)"
        );
        let encoded = serde_json::to_string(&resource).unwrap();
        assert_eq!(encoded, "\"000000000000000000000000000012ab\"");
        assert_eq!(
            serde_json::from_str::<ResourceId>(&encoded).unwrap(),
            resource
        );
    }

    #[test]
    fn malformed_fixed_ids_fail_closed() {
        assert!(serde_json::from_str::<ScopeKey>("\"1234\"").is_err());
        assert!(serde_json::from_str::<ScopeKey>("\"0000000000000000000000000000000z\"").is_err());
    }
}
