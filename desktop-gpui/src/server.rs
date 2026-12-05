use serde_json::{Value, json};
use std::path::Path;
use ylmcl_desktop_host::suite::request;

pub struct ServerRow {
    pub id: String,
    pub name: String,
}
pub struct Desk {
    pub rows: Vec<ServerRow>,
    pub selected: Option<String>,
    pub state: String,
    pub lines: Vec<String>,
}

pub fn load(data: &Path, selected: Option<String>) -> Result<Desk, String> {
    match data.join("server-suite/program/current").try_exists() {
        Ok(false) => return Err("尚未载入服主套件。请选择已签名的套件文件。".into()),
        Err(error) => return Err(error.to_string()),
        Ok(true) => {}
    }
    let rows: Vec<ServerRow> = request(data, json!({"op":"list"}))?
        .as_array()
        .ok_or("管理器的服务器清单无效")?
        .iter()
        .map(|v| {
            Ok::<_, String>(ServerRow {
                id: text(v, "id")?,
                name: text(v, "name")?,
            })
        })
        .collect::<Result<_, _>>()?;
    let selected = selected.filter(|id| rows.iter().any(|r| &r.id == id));
    let (state, lines) = if let Some(id) = selected.as_deref() {
        let state = text(&request(data, json!({"op":"status","id":id}))?, "state")?;
        let lines = serde_json::from_value(request(data, json!({"op":"logs","id":id}))?)
            .map_err(|e| e.to_string())?;
        (state, lines)
    } else {
        (String::new(), Vec::new())
    };
    Ok(Desk {
        rows,
        selected,
        state,
        lines,
    })
}
fn text(v: &Value, key: &str) -> Result<String, String> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("管理器未返回 {key}"))
}

pub fn control(data: &Path, id: &str, start: bool, request_id: &str) -> Result<(), String> {
    let req = if start {
        let prefs = request(data, json!({"op":"preferences","id":id}))?;
        let java = prefs["java"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("请先在服主启动配置中选择 Java")?;
        let jar = prefs["jar"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("请先在服主启动配置中选择服务端 JAR")?;
        json!({"op":"start","id":id,"java":java,"jar":jar,"requestId":request_id})
    } else {
        json!({"op":"stop","id":id,"requestId":request_id})
    };
    request(data, req).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_suite_does_not_start_a_manager_or_create_its_data() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(load(dir.path(),None),Err(message) if message.contains("尚未载入")));
        assert!(!dir.path().join("server-suite").exists());
    }
}
