use fret_docking::extension::{PANELS, PanelDescriptor};
use fret_runtime::{
    ContributionMode, Extension, ExtensionId, ExtensionVersion, LocalContributionKey,
};

fn main() {
    let mut provider = Extension::builder(
        ExtensionId::from_u128(0x555),
        "independent-panel-provider",
        ExtensionVersion::new(1, 0, 0),
    )
    .expect("the source consumer uses a valid provider identity");
    provider
        .contribute_app(
            LocalContributionKey::from_u128(1),
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                title: "Independent inspector".into(),
            },
        )
        .expect("the official descriptor stages without UI or host access");
    let _extension = provider
        .finish()
        .expect("the inert provider definition finishes");
}
