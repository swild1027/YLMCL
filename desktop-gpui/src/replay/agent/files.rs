//! Only named files created inside this replay. No arbitrary path parameter,
//! desktop clipboard, OS pointer or active launcher is used.
use super::*;
use std::path::Component;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Enter,
    Submit,
    Cancel,
    Shell,
}

pub(super) fn sample_root(output: &Path, names: &[String]) -> Result<std::path::PathBuf> {
    use std::os::windows::fs::MetadataExt;
    let root = output.join("drop-samples");
    let local = |p: &Path| {
        std::fs::symlink_metadata(p)
            .is_ok_and(|m| m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0)
    };
    if !local(&root) || !local(&root.join(".ylmcl-test-root")) {
        return Err(issue("Missing or linked file-drop fixture root").into());
    }
    if !root.is_absolute() || !root.join(".ylmcl-test-root").is_file() {
        return Err(issue("The isolated sample directory is missing").into());
    }
    for name in names {
        if !matches!(
            Path::new(name).components().collect::<Vec<_>>().as_slice(),
            [Component::Normal(_)]
        ) || name.contains(['\\', '/', ':', '\0'])
            || name.trim_end_matches(['.', ' ']) != name
            || name.chars().any(char::is_control)
            || !local(&root.join(name))
            || name.to_ascii_lowercase().ends_with(".lnk")
        {
            return Err(issue("Only leaf names of test inputs can be dropped").into());
        }
    }

    Ok(root)
}

pub(super) fn dispatch(
    w: &mut Window,
    cx: &mut App,
    input: &mut Input,
    output: &Path,
    names: Vec<String>,
    phase: Phase,
) -> Result<Value> {
    if input.pressed || input.dropping == matches!(phase, Phase::Enter) {
        return Err(issue("Finish the previous gesture or enter a new drop first").into());
    }
    let size = w.viewport_size();
    let position = point(size.width * 0.5, size.height * 0.5);
    let event = match phase {
        Phase::Shell => unreachable!("OLE needs an unborrowed window"),
        Phase::Enter => {
            if names.is_empty() || names.len() > 100 || cx.has_active_drag() {
                return Err(issue("A drop needs 1–100 local fixtures and a free pointer").into());
            }
            let root = sample_root(output, &names)?;
            input.dropping = true;
            FileDropEvent::Entered {
                position,
                paths: ExternalPaths(names.iter().map(|n| root.join(n)).collect()),
            }
        }
        Phase::Submit | Phase::Cancel => {
            if !names.is_empty() {
                return Err(issue("Paths are fixed at the start of a gesture").into());
            }
            input.dropping = false;
            if matches!(phase, Phase::Submit) {
                FileDropEvent::Submit { position }
            } else {
                FileDropEvent::Exited
            }
        }
    };
    w.render_frame(cx);
    w.dispatch_event(event.to_platform_input(), cx);
    w.render_frame(cx);
    Ok(json!({"entered":input.dropping,"active":w.is_window_active()}))
}
