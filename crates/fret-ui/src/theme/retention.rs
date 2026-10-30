//! Exhaustive retained-data classification for Theme and its nested text values.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fret_core::{Color, Corners, FontId, Px, TextStrutStyle, TextStyle, window::ColorScheme};

use super::{CubicBezier, Theme, ThemeColors, ThemeMetrics};

impl Theme {
    /// Classify the complete owned Theme payload retained by a kernel environment snapshot.
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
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
        } = self;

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
        let _: [&HashSet<String>; 7] = [
            configured_colors,
            configured_metrics,
            configured_corners,
            configured_numbers,
            configured_durations_ms,
            configured_easings,
            configured_text_styles,
        ];
        extra_text_styles.values().all(text_style_is_code_free)
    }
}

fn font_id_is_code_free(font: &FontId) -> bool {
    match font {
        FontId::Ui | FontId::Serif | FontId::Monospace => true,
        FontId::Family(name) => {
            let _: &String = name;
            true
        }
    }
}

fn text_style_is_code_free(style: &TextStyle) -> bool {
    let TextStyle {
        font,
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
        strut_style,
    } = style;
    // The core TextFontTag constructor guarantees owned/inline storage at every ingress,
    // including non-Theme text styles. Cloning these tags cannot retain an Extension address.
    for feature in features {
        let fret_core::TextFontFeatureSetting { tag, value: _ } = feature;
        let _: &fret_core::TextFontTag = tag;
    }
    for axis in axes {
        let fret_core::TextFontAxisSetting { tag, value: _ } = axis;
        let _: &fret_core::TextFontTag = tag;
    }
    font_id_is_code_free(font)
        && strut_style.as_ref().is_none_or(|strut| {
            let TextStrutStyle {
                font,
                size: _,
                line_height: _,
                line_height_em: _,
                leading_distribution: _,
                force: _,
            } = strut;
            font.as_ref().is_none_or(font_id_is_code_free)
        })
}
