use std::num::NonZeroU64;

/// Identifies one generation of application-owned user code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CodeEpoch(NonZeroU64);

impl CodeEpoch {
    pub const fn initial() -> Self {
        Self(NonZeroU64::MIN)
    }

    pub const fn new(value: u64) -> Result<Self, CodeEpochError> {
        match NonZeroU64::new(value) {
            Some(value) => Ok(Self(value)),
            None => Err(CodeEpochError::Zero),
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    pub fn checked_next(self) -> Result<Self, CodeEpochError> {
        self.0
            .checked_add(1)
            .map(Self)
            .ok_or(CodeEpochError::Overflow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CodeEpochError {
    #[error("code epoch must be non-zero")]
    Zero,
    #[error("code epoch overflow requires a supervised restart")]
    Overflow,
}
