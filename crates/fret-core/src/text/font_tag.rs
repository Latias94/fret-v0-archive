use serde::{Deserialize, Deserializer, Serialize, Serializer};
use smol_str::SmolStr;
use std::{convert::Infallible, fmt, ops::Deref, str::FromStr};

/// An owned font feature or variation axis tag.
///
/// Storage is always inline or heap-owned, even when the input uses static storage.
/// All string content is preserved; shaping backends decide which tags they support.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextFontTag(SmolStr);

impl TextFontTag {
    pub fn new(tag: impl AsRef<str>) -> Self {
        // SmolStr 0.2.2's char iterator only builds inline or heap storage, bypassing
        // both explicit static strings and the long-whitespace static interner.
        Self(tag.as_ref().chars().collect())
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl Deref for TextFontTag {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl AsRef<str> for TextFontTag {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for TextFontTag {
    fn from(tag: &str) -> Self {
        Self::new(tag)
    }
}

impl From<String> for TextFontTag {
    fn from(tag: String) -> Self {
        Self::new(tag)
    }
}

impl fmt::Display for TextFontTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl FromStr for TextFontTag {
    type Err = Infallible;

    fn from_str(tag: &str) -> Result<Self, Self::Err> {
        Ok(Self::new(tag))
    }
}

impl Serialize for TextFontTag {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TextFontTag {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer).map(Self::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::value::{BorrowedStrDeserializer, Error};
    use std::{collections::hash_map::DefaultHasher, hash::Hasher};

    const LONG_TAG: &str = "unknown-font-tag-longer-than-inline-storage";
    const LONG_WHITESPACE: &str = "\n\n                                ";

    #[test]
    fn static_inputs_are_copied_into_inline_or_heap_storage() {
        for text in ["liga", LONG_TAG, LONG_WHITESPACE] {
            let input = SmolStr::new_static(text);
            let tag = TextFontTag::new(&input);

            assert_eq!(tag.as_str(), input.as_str());
            assert_ne!(tag.as_ptr(), input.as_ptr());
            assert_eq!(tag.0.is_heap_allocated(), text.len() > 23);
        }
    }

    #[test]
    fn long_whitespace_bypasses_static_interning() {
        let input = SmolStr::new(LONG_WHITESPACE);
        assert!(!input.is_heap_allocated());

        let tag = TextFontTag::new(&input);

        assert_eq!(tag.as_str(), LONG_WHITESPACE);
        assert_ne!(tag.as_ptr(), input.as_ptr());
        assert!(tag.0.is_heap_allocated());
    }

    #[test]
    fn clones_preserve_ownership_after_the_original_is_dropped() {
        for text in ["liga", LONG_TAG, LONG_WHITESPACE] {
            let input = SmolStr::new_static(text);
            let tag = TextFontTag::new(&input);
            let cloned = tag.clone();
            assert_eq!(cloned, tag);
            drop(tag);

            assert_eq!(cloned.as_str(), input.as_str());
            assert_ne!(cloned.as_ptr(), input.as_ptr());
            assert_eq!(cloned.0.is_heap_allocated(), text.len() > 23);
        }
    }

    #[test]
    fn deserialization_copies_borrowed_static_inputs() {
        for text in ["liga", LONG_TAG, LONG_WHITESPACE] {
            let input = SmolStr::new_static(text);
            let deserializer = BorrowedStrDeserializer::<Error>::new(input.as_str());
            let tag = TextFontTag::deserialize(deserializer).unwrap();
            let cloned = tag.clone();
            assert_eq!(tag.as_str(), input.as_str());
            assert_ne!(tag.as_ptr(), input.as_ptr());
            assert_eq!(tag.0.is_heap_allocated(), text.len() > 23);
            drop(tag);

            assert_eq!(cloned.as_str(), input.as_str());
            assert_ne!(cloned.as_ptr(), input.as_ptr());
            assert_eq!(cloned.0.is_heap_allocated(), text.len() > 23);
        }
    }

    #[test]
    fn string_wire_format_roundtrips_without_content_validation() {
        for text in [
            "",
            "liga",
            "unknown",
            LONG_TAG,
            LONG_WHITESPACE,
            "字体轴🦀",
            "未知字体轴🦀未知字体轴🦀",
            "\0\"\\\n\t",
        ] {
            let tag = TextFontTag::new(text);
            let json = serde_json::to_string(&tag).unwrap();
            assert_eq!(json, serde_json::to_string(text).unwrap());
            let decoded: TextFontTag = serde_json::from_str(&json).unwrap();

            assert_eq!(decoded, tag);
            assert_eq!(decoded.as_str(), text);
            assert_eq!(decoded.0.is_heap_allocated(), text.len() > 23);
        }
    }

    #[test]
    fn conversions_and_clones_have_consistent_equality_and_hashes() {
        for text in ["", "liga", LONG_TAG, LONG_WHITESPACE, "字体轴🦀"] {
            let tag = TextFontTag::new(SmolStr::new_static(text));
            let mut expected_hash = DefaultHasher::new();
            std::hash::Hash::hash(text, &mut expected_hash);

            for equivalent in [
                tag.clone(),
                TextFontTag::from(text),
                TextFontTag::from(text.to_owned()),
                text.parse::<TextFontTag>().unwrap(),
            ] {
                assert_eq!(equivalent, tag);
                assert_eq!(equivalent.as_ref(), text);
                assert_eq!(equivalent.to_string(), text);

                let mut hash = DefaultHasher::new();
                std::hash::Hash::hash(&equivalent, &mut hash);
                assert_eq!(hash.finish(), expected_hash.finish());
            }
        }
    }
}
