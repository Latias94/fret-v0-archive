use fret_runtime::{Entity, RejectedEntity, UpdateCx};

pub struct Workspace {
    pub editors: Vec<Entity<u32>>,
}

pub fn create_editor(
    workspace: &mut Workspace,
    cx: &mut UpdateCx<'_, Workspace>,
) -> Result<(), Box<RejectedEntity<u32>>> {
    let editor = cx.try_new_entity(1_u32)?;
    workspace.editors.push(editor);
    Ok(())
}
