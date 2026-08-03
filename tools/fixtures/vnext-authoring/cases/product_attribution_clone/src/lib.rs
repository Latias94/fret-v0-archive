use fret_runtime::window_publication::WindowUiProductAttribution;

pub fn forbidden() {
    let attribution = WindowUiProductAttribution::incomplete();
    let _duplicate = attribution.clone();
}
