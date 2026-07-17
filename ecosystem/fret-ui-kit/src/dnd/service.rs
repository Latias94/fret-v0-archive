use fret_runtime::{Application, Model, ModelStore};
use fret_ui::ElementContext;
use fret_ui::action::ActionCx;

use super::{controller::DndControllerService, registry::DndRegistryService};

#[derive(Default)]
pub(crate) struct DndService {
    pub(crate) registry: DndRegistryService,
    pub(crate) controller: DndControllerService,
}

#[derive(Clone)]
pub struct DndServiceModel {
    pub(crate) model: Model<DndService>,
}

#[derive(Default)]
struct DndServiceModelGlobal {
    model: Option<DndServiceModel>,
}

pub fn dnd_service_model_global(app: &mut Application) -> DndServiceModel {
    app.with_global_mut_untracked(DndServiceModelGlobal::default, |st, app| {
        if let Some(model) = st.model.clone() {
            return model;
        }

        let model = DndServiceModel {
            model: app.models_mut().insert(DndService::default()),
        };
        st.model = Some(model.clone());
        model
    })
}

pub fn dnd_service_model(cx: &mut ElementContext<'_>) -> DndServiceModel {
    dnd_service_model_global(cx.app)
}

pub(crate) fn update_dnd<R>(
    models: &mut ModelStore,
    svc: &DndServiceModel,
    f: impl FnOnce(&mut DndService) -> R,
) -> Option<R> {
    models.update(&svc.model, f).ok()
}

pub(crate) fn read_dnd<R>(
    models: &ModelStore,
    svc: &DndServiceModel,
    f: impl FnOnce(&DndService) -> R,
) -> Option<R> {
    models.read(&svc.model, f).ok()
}

pub(crate) fn read_dnd_action<R>(
    action_cx: &ActionCx<'_>,
    svc: &DndServiceModel,
    f: impl FnOnce(&DndService) -> R,
) -> Option<R> {
    action_cx.read_model(&svc.model, f)
}

pub(crate) fn update_dnd_action<R>(
    action_cx: &mut ActionCx<'_>,
    svc: &DndServiceModel,
    f: impl FnOnce(&mut DndService) -> R,
) -> Option<R> {
    action_cx.update_model(&svc.model, f)
}
