use fret_ui::{ElementContext, Theme, ThemeSnapshot};

pub trait ElementContextThemeExt {
    fn with_theme<R>(&mut self, f: impl FnOnce(&Theme) -> R) -> R;

    fn theme_snapshot(&mut self) -> ThemeSnapshot;
}

impl ElementContextThemeExt for ElementContext<'_> {
    fn with_theme<R>(&mut self, f: impl FnOnce(&Theme) -> R) -> R {
        f(self.theme())
    }

    fn theme_snapshot(&mut self) -> ThemeSnapshot {
        self.theme().snapshot()
    }
}
