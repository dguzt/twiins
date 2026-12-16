//! Keeps sign-in links coming to Twiins. The app takes them back every time it starts.

#[derive(Debug, Default)]
pub struct LinkWatch {
    claims: u32,
    quiet_checks: u32,
}

impl LinkWatch {
    const MOST_CLAIMS: u32 = 10;
    const QUIET_CHECKS_TO_FORGET: u32 = 12;

    pub(crate) fn gave_up(&self) -> bool {
        self.claims >= Self::MOST_CLAIMS
    }

    pub(crate) fn all_is_well(&mut self) {
        self.quiet_checks += 1;
        if self.quiet_checks >= Self::QUIET_CHECKS_TO_FORGET {
            *self = Self::default();
        }
    }

    /// Whether to try again, counting this try. macOS may ask the person each time, so tries run out.
    pub(crate) fn may_claim(&mut self) -> bool {
        self.quiet_checks = 0;
        self.claims += 1;
        self.claims <= Self::MOST_CLAIMS
    }
}
