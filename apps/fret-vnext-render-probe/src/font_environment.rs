use anyhow::{Context, Result, ensure};
use fret_assets::{AssetLocator, AssetResolver, InMemoryAssetResolver};
use fret_core::{FrameId, TextFontFamilyConfig};
use fret_render_wgpu::Renderer;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub(crate) struct FontAsset {
    locator: AssetLocator,
    revision: u64,
    bytes: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct FontEnvironment {
    profile: &'static str,
    pub assets: Vec<FontAsset>,
    loaded_faces: usize,
    available_families: Vec<String>,
    family_config: TextFontFamilyConfig,
    font_stack_key: u64,
}

pub(crate) fn validate_request(bundled_fonts: bool, diagnostics: bool) -> Result<()> {
    if !bundled_fonts {
        return Ok(());
    }
    let system_fonts = std::env::var("FRET_TEXT_SYSTEM_FONTS").unwrap_or_default();
    ensure!(
        matches!(
            system_fonts.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
        "--bundled-fonts requires FRET_TEXT_SYSTEM_FONTS=0 before process startup"
    );
    if diagnostics {
        ensure!(
            std::env::var("FRET_TEXT_FONT_TRACE_ALL")
                .is_ok_and(|value| !value.trim().is_empty() && value.trim() != "0"),
            "--bundled-fonts --diagnostics requires FRET_TEXT_FONT_TRACE_ALL=1 for resolved-family evidence"
        );
    }
    Ok(())
}

pub(crate) fn configure(renderer: &mut Renderer) -> Result<FontEnvironment> {
    ensure!(
        renderer.system_font_rescan_seed().is_none(),
        "bundled probe renderer still has system fonts enabled"
    );
    let profile = fret_fonts::default_profile();
    let profiles = [
        (fret_fonts::bundled_asset_bundle(), profile),
        (
            fret_fonts_cjk::bundled_asset_bundle(),
            fret_fonts_cjk::default_profile(),
        ),
        (
            fret_fonts_emoji::bundled_asset_bundle(),
            fret_fonts_emoji::default_profile(),
        ),
    ];
    let mut resolver = InMemoryAssetResolver::new();
    for (bundle, profile) in &profiles {
        resolver.insert_bundle_entries(bundle.clone(), profile.asset_entries());
    }
    let face_count = profiles
        .iter()
        .map(|(_, profile)| profile.faces.len())
        .sum();
    let mut assets = Vec::with_capacity(face_count);
    let mut blobs = Vec::with_capacity(face_count);
    for face in profiles.iter().flat_map(|(_, profile)| profile.faces) {
        let resolved = resolver
            .resolve_bytes(&face.asset_request())
            .with_context(|| format!("cannot resolve bundled font {}", face.asset_key))?;
        assets.push(FontAsset {
            locator: resolved.locator,
            revision: resolved.revision.0,
            bytes: resolved.bytes.len(),
        });
        blobs.push(resolved.bytes.to_vec());
    }
    let loaded_faces = renderer.add_fonts(blobs);
    ensure!(
        loaded_faces == face_count,
        "expected {face_count} bundled faces, loaded {loaded_faces}"
    );
    let available_families = renderer.all_font_names();
    let expected_families: Vec<_> = profiles
        .iter()
        .flat_map(|(_, profile)| profile.expected_family_names)
        .collect();
    ensure!(
        available_families.len() == expected_families.len()
            && expected_families
                .iter()
                .all(|expected| available_families.iter().any(|actual| actual == *expected)),
        "unexpected bundled family catalog: {available_families:?}"
    );
    let family_config = TextFontFamilyConfig {
        ui_sans: profile
            .ui_sans_families
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        ui_serif: profile
            .ui_serif_families
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        ui_mono: profile
            .ui_mono_families
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        common_fallback: profiles
            .iter()
            .flat_map(|(_, profile)| profile.common_fallback_families)
            .map(|name| (*name).to_string())
            .collect(),
        ..Default::default()
    };
    renderer.set_text_font_families(&family_config);
    Ok(FontEnvironment {
        profile: "probe-ui-cjk-emoji-v1",
        assets,
        loaded_faces,
        available_families,
        family_config,
        font_stack_key: renderer.text_font_stack_key(),
    })
}

// This bounded trace observes startup preparation through the first rendered frame. It is not
// a complete list of every row and is never enabled by the probe's timing-only font mode.
pub(crate) fn first_frame_resolution(renderer: &Renderer, frame: FrameId) -> serde_json::Value {
    let trace = renderer.text_font_trace_snapshot(frame);
    let perf = renderer.text_diagnostics_snapshot(frame);
    serde_json::json!({
        "frame_id": frame.0,
        "scope": "prepared text since begin_text_diagnostics_frame; bounded run trace",
        "font_stack_key": perf.font_stack_key,
        "missing_glyphs": perf.frame_missing_glyphs,
        "texts_with_missing_glyphs": perf.frame_texts_with_missing_glyphs,
        "runs": trace.entries.iter().map(|entry| serde_json::json!({
            "text_preview": entry.text_preview,
            "text_len_bytes": entry.text_len_bytes,
            "requested_font": entry.font,
            "missing_glyphs": entry.missing_glyphs,
            "families": entry.families.iter().map(|family| serde_json::json!({
                "family": family.family,
                "glyphs": family.glyphs,
                "missing_glyphs": family.missing_glyphs,
                "class": format!("{:?}", family.class),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn validate_resolution(resolution: &serde_json::Value) -> Result<()> {
    let runs = resolution["runs"]
        .as_array()
        .context("missing resolved-run trace")?;
    let has_resolved_text = runs.iter().any(|run| {
        run["text_len_bytes"].as_u64().is_some_and(|len| len > 0)
            && run["families"]
                .as_array()
                .is_some_and(|families| !families.is_empty())
    });
    ensure!(
        resolution["missing_glyphs"] == 0 && has_resolved_text,
        "bundled first-frame text has missing glyphs or no resolved-family trace"
    );
    ensure!(
        runs.iter().all(|run| {
            run["families"].as_array().is_some_and(|families| {
                if families.is_empty() {
                    run["text_len_bytes"] == 0 && run["missing_glyphs"] == 0
                } else {
                    families.iter().all(|family| {
                        family["family"].as_str().is_some_and(|name| {
                            [
                                fret_fonts::default_profile(),
                                fret_fonts_cjk::default_profile(),
                                fret_fonts_emoji::default_profile(),
                            ]
                            .iter()
                            .any(|profile| profile.expected_family_names.contains(&name))
                        })
                    })
                }
            })
        }),
        "bundled first-frame trace has an absent or unexpected resolved family"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{TextConstraints, TextInput, TextService, TextStyle};

    #[test]
    fn resolved_trace_accepts_empty_text_beside_resolved_nonempty_text() {
        let resolution = serde_json::json!({
            "missing_glyphs": 0,
            "runs": [
                {"text_len_bytes": 1, "missing_glyphs": 0, "families": [{"family": "Inter"}]},
                {"text_len_bytes": 0, "missing_glyphs": 0, "families": []},
            ],
        });
        validate_resolution(&resolution)
            .expect("empty input and mirror runs have no glyph family to resolve");
    }

    #[test]
    fn empty_text_exception_preserves_missing_and_unknown_family_rejection() {
        let resolved = serde_json::json!({
            "text_len_bytes": 1, "missing_glyphs": 0, "families": [{"family": "Inter"}],
        });
        for invalid in [
            serde_json::json!({"text_len_bytes": 1, "missing_glyphs": 0, "families": []}),
            serde_json::json!({"text_len_bytes": 0, "missing_glyphs": 1, "families": []}),
            serde_json::json!({"missing_glyphs": 0, "families": []}),
            serde_json::json!({"text_len_bytes": 0, "missing_glyphs": 0}),
            serde_json::json!({"text_len_bytes": 1, "missing_glyphs": 0, "families": [{"family": "unexpected system font"}]}),
        ] {
            assert!(
                validate_resolution(&serde_json::json!({
                    "missing_glyphs": 0, "runs": [resolved, invalid],
                }))
                .is_err()
            );
        }
        for runs in [
            serde_json::json!([]),
            serde_json::json!([{"text_len_bytes": 0, "missing_glyphs": 0, "families": []}]),
        ] {
            assert!(
                validate_resolution(&serde_json::json!({
                    "missing_glyphs": 0, "runs": runs,
                }))
                .is_err()
            );
        }
        assert!(
            validate_resolution(&serde_json::json!({
                "missing_glyphs": 1, "runs": [resolved],
            }))
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires fixed fonts and trace; required hardware typing/IME glyph coverage"]
    fn bundled_fonts_resolve_fixed_typing_ime_characters() {
        validate_request(true, true).expect("explicit bundled diagnostic environment required");
        let context = pollster::block_on(fret_render_wgpu::WgpuContext::new())
            .expect("a real GPU adapter is required; absence is not a passing result");
        eprintln!("U26 typing font adapter: {:?}", context.adapter.get_info());
        let mut renderer = Renderer::new(&context.adapter, &context.device);
        let environment = configure(&mut renderer).expect("all fixed font assets must load");
        eprintln!(
            "U26 typing font bootstrap: {}",
            serde_json::to_string(&environment).unwrap()
        );
        renderer.begin_text_diagnostics_frame();
        let (empty, metrics) = renderer.prepare(
            &TextInput::plain("", TextStyle::default()),
            TextConstraints::default(),
        );
        assert_eq!(metrics.size.width.0, 0.0);
        renderer.release(empty);
        for text in ["a😀z", "a😀文z", "a😀文", "a😀文候", "a😀文!"] {
            let (blob, metrics) = renderer.prepare(
                &TextInput::plain(text, TextStyle::default()),
                TextConstraints::default(),
            );
            assert!(metrics.size.width.0 > 0.0);
            renderer.release(blob);
        }
        let resolved = first_frame_resolution(&renderer, FrameId(1));
        eprintln!("U26 typing font resolution: {resolved}");
        validate_resolution(&resolved)
            .expect("the unchanged typing script must resolve every glyph");
    }

    #[test]
    #[ignore = "requires FRET_TEXT_SYSTEM_FONTS=0 and FRET_TEXT_FONT_TRACE_ALL=1; actual GPU"]
    fn bundled_fonts_resolve_probe_content_and_reject_missing_glyph_evidence() {
        validate_request(true, true).expect("explicit bundled diagnostic environment required");
        let context = pollster::block_on(fret_render_wgpu::WgpuContext::new())
            .expect("a real GPU adapter is required; absence is not a passing result");
        eprintln!("U26 bundled-font adapter: {:?}", context.adapter.get_info());
        let mut renderer = Renderer::new(&context.adapter, &context.device);
        let environment = configure(&mut renderer).expect("all fixed font assets must load");
        eprintln!(
            "U26 bundled-font bootstrap: {}",
            serde_json::to_string(&environment).unwrap()
        );
        assert_eq!(environment.profile, "probe-ui-cjk-emoji-v1");
        assert_eq!(environment.assets.len(), 8);
        renderer.begin_text_diagnostics_frame();
        for text in [
            "Fret vNext — scene revision 0",
            "Local panel revision 123456789 / scene 0",
            "●",
            "Retained row 09999 — scene 0",
        ] {
            let (blob, metrics) = renderer.prepare(
                &TextInput::plain(text, TextStyle::default()),
                TextConstraints::default(),
            );
            assert!(
                metrics.size.width.0 > 0.0,
                "{text:?} must have visible width"
            );
            renderer.release(blob);
        }
        let resolved = first_frame_resolution(&renderer, FrameId(1));
        eprintln!("U26 bundled-font resolved content: {resolved}");
        validate_resolution(&resolved).expect("all workload characters must resolve");
        assert!(resolved["runs"].as_array().unwrap().iter().all(|run| {
            run["families"].as_array().is_some_and(|families| {
                !families.is_empty() && families.iter().all(|family| family["family"] == "Inter")
            })
        }));

        renderer.begin_text_diagnostics_frame();
        let (blob, _) = renderer.prepare(
            &TextInput::plain("\u{0378}", TextStyle::default()),
            TextConstraints::default(),
        );
        let missing = first_frame_resolution(&renderer, FrameId(2));
        eprintln!("U26 bundled-font negative control: {missing}");
        assert!(missing["missing_glyphs"].as_u64().unwrap() > 0);
        assert!(validate_resolution(&missing).is_err());
        renderer.release(blob);
    }
}
