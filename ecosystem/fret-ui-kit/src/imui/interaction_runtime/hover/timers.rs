use fret_runtime::TimerToken;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct HoverTimerTokens {
    pub(super) stationary: Option<TimerToken>,
    pub(super) delay_short: Option<TimerToken>,
    pub(super) delay_normal: Option<TimerToken>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoverTimerKind {
    Stationary,
    DelayShort,
    DelayNormal,
}

impl HoverTimerTokens {
    pub(super) fn take_matching(&mut self, token: TimerToken) -> Option<HoverTimerKind> {
        let (slot, kind) = if self.stationary == Some(token) {
            (&mut self.stationary, HoverTimerKind::Stationary)
        } else if self.delay_short == Some(token) {
            (&mut self.delay_short, HoverTimerKind::DelayShort)
        } else if self.delay_normal == Some(token) {
            (&mut self.delay_normal, HoverTimerKind::DelayNormal)
        } else {
            return None;
        };
        *slot = None;
        Some(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_token_is_consumed_once() {
        let token = TimerToken(1);
        let mut tokens = HoverTimerTokens {
            stationary: Some(token),
            delay_short: Some(TimerToken(2)),
            delay_normal: Some(TimerToken(3)),
        };

        assert_eq!(
            tokens.take_matching(token),
            Some(HoverTimerKind::Stationary)
        );
        assert_eq!(tokens.take_matching(token), None);
        assert_eq!(tokens.delay_short, Some(TimerToken(2)));
        assert_eq!(tokens.delay_normal, Some(TimerToken(3)));
    }

    #[test]
    fn stale_token_does_not_change_current_tokens() {
        let expected = HoverTimerTokens {
            stationary: Some(TimerToken(1)),
            delay_short: Some(TimerToken(2)),
            delay_normal: Some(TimerToken(3)),
        };
        let mut tokens = expected;

        assert_eq!(tokens.take_matching(TimerToken(99)), None);
        assert_eq!(tokens.stationary, expected.stationary);
        assert_eq!(tokens.delay_short, expected.delay_short);
        assert_eq!(tokens.delay_normal, expected.delay_normal);
    }
}
