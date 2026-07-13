use crate::owner::CodeOrigin;
use crate::restart::UserDispatchError;

/// One queue drain split into work accepted by the current runtime and typed rejections.
pub struct OriginDrain<T> {
    accepted: Vec<T>,
    rejected: Vec<RejectedOrigin<T>>,
}

impl<T> OriginDrain<T> {
    pub(crate) fn new(accepted: Vec<T>, rejected: Vec<RejectedOrigin<T>>) -> Self {
        Self { accepted, rejected }
    }

    pub fn accepted(&self) -> &[T] {
        &self.accepted
    }

    pub fn rejected(&self) -> &[RejectedOrigin<T>] {
        &self.rejected
    }

    pub fn into_parts(self) -> (Vec<T>, Vec<RejectedOrigin<T>>) {
        (self.accepted, self.rejected)
    }
}

/// A queued value rejected because its mandatory origin is no longer valid.
#[derive(Debug)]
pub struct RejectedOrigin<T> {
    origin: CodeOrigin,
    reason: UserDispatchError,
    item: T,
}

impl<T> RejectedOrigin<T> {
    pub(crate) fn new(origin: CodeOrigin, reason: UserDispatchError, item: T) -> Self {
        Self {
            origin,
            reason,
            item,
        }
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn reason(&self) -> &UserDispatchError {
        &self.reason
    }

    pub fn item(&self) -> &T {
        &self.item
    }

    pub fn into_item(self) -> T {
        self.item
    }
}
