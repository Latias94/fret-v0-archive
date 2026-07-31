use std::path::Path;

pub(crate) fn sanitize_package_name(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("package name cannot be empty".to_string());
    }

    let mut out = String::with_capacity(raw.len());
    for character in raw.chars() {
        let character = if character.is_ascii_whitespace() {
            '-'
        } else {
            character
        };
        if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
            out.push(character.to_ascii_lowercase());
        } else {
            return Err(format!(
                "invalid package name: `{raw}` (unsupported character: `{character}`)"
            ));
        }
    }

    Ok(out)
}

pub(crate) fn workspace_prefix_from_out_dir(
    workspace_root: &Path,
    out_dir: &Path,
) -> Result<String, String> {
    let workspace_root = workspace_root.canonicalize().map_err(|error| {
        format!(
            "failed to canonicalize workspace root `{}`: {error}",
            workspace_root.display()
        )
    })?;
    let out_dir = out_dir.canonicalize().map_err(|error| {
        format!(
            "failed to canonicalize output directory `{}`: {error}",
            out_dir.display()
        )
    })?;

    let Ok(relative) = out_dir.strip_prefix(&workspace_root) else {
        return Err(format!(
            "output directory must be inside the workspace root\n  workspace: {}\n  output:    {}",
            workspace_root.display(),
            out_dir.display()
        ));
    };

    let depth = relative.components().count();
    if depth == 0 {
        return Ok(".".to_string());
    }
    Ok(std::iter::repeat_n("..", depth)
        .collect::<Vec<_>>()
        .join("/"))
}
