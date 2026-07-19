#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct InputTextFilters {
    pub decimal: bool,
    pub hexadecimal: bool,
    pub scientific: bool,
    pub uppercase: bool,
    pub no_blank: bool,
}

impl InputTextFilters {
    pub const fn none() -> Self {
        Self {
            decimal: false,
            hexadecimal: false,
            scientific: false,
            uppercase: false,
            no_blank: false,
        }
    }

    pub const fn decimal() -> Self {
        Self::none().with_decimal()
    }

    pub const fn hexadecimal() -> Self {
        Self::none().with_hexadecimal()
    }

    pub const fn scientific() -> Self {
        Self::none().with_scientific()
    }

    pub const fn uppercase() -> Self {
        Self::none().with_uppercase()
    }

    pub const fn no_blank() -> Self {
        Self::none().with_no_blank()
    }

    pub const fn with_decimal(mut self) -> Self {
        self.decimal = true;
        self
    }

    pub const fn with_hexadecimal(mut self) -> Self {
        self.hexadecimal = true;
        self
    }

    pub const fn with_scientific(mut self) -> Self {
        self.scientific = true;
        self
    }

    pub const fn with_uppercase(mut self) -> Self {
        self.uppercase = true;
        self
    }

    pub const fn with_no_blank(mut self) -> Self {
        self.no_blank = true;
        self
    }

    pub const fn is_empty(self) -> bool {
        !self.decimal && !self.hexadecimal && !self.scientific && !self.uppercase && !self.no_blank
    }

    pub(in crate::imui) const fn into_filter_spec(self) -> fret_ui::element::TextInputFilterSpec {
        let Self {
            decimal,
            hexadecimal,
            scientific,
            uppercase,
            no_blank,
        } = self;
        let mut spec = fret_ui::element::TextInputFilterSpec::none();
        if decimal {
            spec = spec.with_decimal();
        }
        if hexadecimal {
            spec = spec.with_hexadecimal();
        }
        if scientific {
            spec = spec.with_scientific();
        }
        if uppercase {
            spec = spec.with_uppercase();
        }
        if no_blank {
            spec = spec.with_no_blank();
        }
        spec
    }
}
