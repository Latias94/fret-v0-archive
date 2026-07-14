use crate::owner::CodeOrigin;

/// A payload whose provenance must be validated before the payload is interpreted.
///
/// The payload accessors are runtime-private so adapters cannot accidentally deserialize or
/// dispatch stale typed data before owner and epoch validation.
pub(crate) struct OriginEnvelope<T> {
    origin: CodeOrigin,
    payload: T,
}

impl<T> OriginEnvelope<T> {
    pub(crate) const fn new(origin: CodeOrigin, payload: T) -> Self {
        Self { origin, payload }
    }

    pub(crate) const fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub(crate) fn into_payload(self) -> T {
        self.payload
    }
}
