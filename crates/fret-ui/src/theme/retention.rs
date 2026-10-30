//! Sealed immutable Theme capture and retained-data classification.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fret_core::{Color, Corners, Px, TextStyle, window::ColorScheme};

use super::{CubicBezier, Theme, ThemeColors, ThemeMetrics};

/// A Theme capture whose pointer-bearing text tags have been copied into owned storage.
///
/// Construction is private to this module, and callers receive no mutable Theme access.
#[derive(Clone)]
pub(crate) struct RetainedTheme {
    theme: Theme,
}

impl RetainedTheme {
    pub(crate) fn capture(theme: &Theme) -> Self {
        let mut theme = theme.clone();
        for style in theme.extra_text_styles.values_mut() {
            let TextStyle {
                font: _,
                size: _,
                weight: _,
                slant: _,
                line_height: _,
                line_height_em: _,
                line_height_policy: _,
                letter_spacing_em: _,
                features,
                axes,
                vertical_placement: _,
                leading_distribution: _,
                strut_style: _,
            } = style;
            // SmolStr::clone preserves new_static pointers. Collecting chars constructs only
            // inline/heap storage, including long whitespace strings that SmolStr::new interns.
            for feature in features {
                let fret_core::TextFontFeatureSetting { tag, value: _ } = feature;
                *tag = tag.chars().collect();
            }
            for axis in axes {
                let fret_core::TextFontAxisSetting { tag, value: _ } = axis;
                *tag = tag.chars().collect();
            }
        }
        Self { theme }
    }

    pub(crate) fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Classify the complete owned Theme payload retained by a kernel environment snapshot.
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self { theme } = self;
        let Theme {
            name,
            author,
            url,
            color_scheme,
            colors,
            metrics,
            extra_colors,
            extra_metrics,
            extra_corners,
            extra_numbers,
            extra_durations_ms,
            extra_easings,
            extra_text_styles,
            configured_colors,
            configured_metrics,
            configured_corners,
            configured_numbers,
            configured_durations_ms,
            configured_easings,
            configured_text_styles,
            revision,
        } = theme;

        // Metadata strings, including URLs, are owned data, not executable authority.
        let _: (&String, &Option<String>, &Option<String>) = (name, author, url);
        // ThemeColors/ThemeMetrics are scalar aggregates of closed fret_core Color/Px DTOs;
        // CubicBezier below contains only four f32 values.
        let _: (&Option<ColorScheme>, &ThemeColors, &ThemeMetrics, &u64) =
            (color_scheme, colors, metrics, revision);
        // Token tables contain only owned keys, scalars, and closed geometry/color DTOs.
        let _: &Arc<HashMap<String, Color>> = extra_colors;
        let _: &Arc<HashMap<String, Px>> = extra_metrics;
        let _: &HashMap<String, Corners> = extra_corners;
        let _: &HashMap<String, f32> = extra_numbers;
        let _: &HashMap<String, u32> = extra_durations_ms;
        let _: &HashMap<String, CubicBezier> = extra_easings;
        // The sealed constructor copied features/axes tags into inline/heap storage. The other
        // TextStyle fields, including optional strut style and FontId::Family(String), contain
        // only closed data with owned family names.
        let _: &HashMap<String, TextStyle> = extra_text_styles;
        let _: [&HashSet<String>; 7] = [
            configured_colors,
            configured_metrics,
            configured_corners,
            configured_numbers,
            configured_durations_ms,
            configured_easings,
            configured_text_styles,
        ];
        true
    }
}
