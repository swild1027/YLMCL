//! Scoped preference edits keep the unrelated fields currently on disk.
//! The caller holds the server mutex and has pinned the registered directory.
use super::{json, modpacks, Preferences, Value};
use std::path::Path;

pub(super) fn save(dir: &Path, root: &Path, req: &Value) -> Result<Value, String> {
    if req["resetOverviewDisplay"] == true {
        let mut prefs = Preferences::load(dir)?;
        prefs.reset_overview();
        prefs.save(dir)?;
        return Ok(Value::Null);
    }
    if let Some(expected) = req.get("expectedCommands") {
        let expected: Vec<String> =
            serde_json::from_value(expected.clone()).map_err(|_| "快捷命令基线无效")?;
        let next: Vec<String> = serde_json::from_value(req["preferences"]["commands"].clone())
            .map_err(|_| "快捷命令清单无效")?;
        let mut prefs = Preferences::load(dir)?;
        if prefs.commands != expected {
            return Err("快捷命令已在别处更改，请重新读取后再编辑。".into());
        }
        prefs.commands = next;
        prefs.save(dir)?;
        return Ok(Value::Null);
    }
    if let Some(expected) = req.get("expectedClients") {
        let expected: Vec<String> =
            serde_json::from_value(expected.clone()).map_err(|_| "关联客户端基线无效")?;
        let next: Vec<String> = serde_json::from_value(req["preferences"]["clients"].clone())
            .map_err(|_| "关联客户端清单无效")?;
        let mut p = Preferences::load(dir)?;
        if p.clients != expected {
            return Err("关联的客户端已在别处更改。请核对已保存内容后重新编辑。".into());
        }
        p.clients = next;
        p.save(dir)?;
        return Ok(Value::Null);
    }
    if let Some(expected) = req.get("expectedJvmArgs") {
        let expected = expected.as_str().ok_or("JVM 基线格式无效")?;
        let next = req["preferences"]["jvmArgs"]
            .as_str()
            .ok_or("缺少 JVM 参数")?;
        // This branch runs under the registered server's dispatch
        // mutex. Check and change only the edited field.
        let mut p = Preferences::load(dir)?;
        if let Some(policy) = req.get("expectedJvmPolicy") {
            if policy != &json!(p.jvm_policy) {
                return Err("启动策略已在别处更改，请重新读取。".into());
            }
            p.jvm_policy = serde_json::from_value(req["preferences"]["jvmPolicy"].clone())
                .map_err(|_| "启动策略格式无效")?;
        }
        let baseline = if req.get("expectedJvmPolicy").is_some() {
            p.editor_args(root)
        } else {
            p.jvm_args.clone().unwrap_or_else(|| "-Xmx1024M".into())
        };
        if baseline != expected {
            return Err("这台服务器的 JVM 参数已在别处保存；请重新读取后再修改。".into());
        }
        if next != expected {
            p.explicit_heap = true;
            p.jvm_args = Some(next.into());
        }
        p.save(dir)?;
        return Ok(Value::Null);
    }
    let mut p: Preferences =
        serde_json::from_value(req["preferences"].clone()).map_err(|e| e.to_string())?;
    if modpacks::launch(root)?.is_some() {
        if !p.jar.is_empty() && p.jar != modpacks::MANAGED_TARGET {
            return Err("受管整合包按安装记录启动，不能单独更换 JAR。".into());
        }
        p.jar = modpacks::MANAGED_TARGET.into();
    }
    p.save(dir)?;
    Ok(Value::Null)
}
