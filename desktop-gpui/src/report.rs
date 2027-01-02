//! Local detail and public summaries have different disclosure rules.
//! Never derive a GitHub body by trying to scrub a raw log.
use gpui_kit::{
    component::{
        WindowExt,
        button::{Button, ButtonVariants},
    },
    *,
};
use std::{
    collections::VecDeque,
    io::Write as _,
    sync::{Arc, Mutex},
};
use ylmcl_contract::{CommandError, DownloadTaskSnapshot as Snapshot, ErrorCode};

const VERSION: &str = env!("CARGO_PKG_VERSION");
// Wire format v1. Only five bounded integers may leave the process.
const HOSTS: [&str; 7] = [
    "resources.download.minecraft.net",
    "libraries.minecraft.net",
    "maven.fabricmc.net",
    "piston-data.mojang.com",
    "bmclapi2.bangbang93.com",
    "cdn.modrinth.com",
    "maven.minecraftforge.net",
];
const REASONS: [&str; 16] = [
    "HTTP 403",
    "HTTP 404",
    "HTTP 429",
    "HTTP 500",
    "HTTP 502",
    "HTTP 503",
    "HTTP 504",
    "checksum",
    "size",
    "timeout",
    "connection",
    "cooldown",
    "access",
    "storage",
    "signature",
    "archive",
];
fn classify(e: &CommandError) -> u8 {
    use ErrorCode::*;
    match e.code {
        JavaNotFound => 1,
        InvalidArgument => 2,
        NetworkFailed => 3,
        SourceCooling => 4,
        LinkRequiresAction => 5,
        Cancelled => 6,
        Committed => 7,
        InstallFailed => 8,
        AuthFailed => 9,
        AuthNotConfigured => 10,
        AuthRejected => 11,
        NeedsReauth => 12,
        AuthExpired => 13,
        XboxRestricted => 14,
        NoEntitlement => 15,
        CredentialStorageFailed => 16,
    }
}
fn cause(text: &str) -> (u8, u8) {
    let reason = category(text);
    let id = REASONS
        .iter()
        .position(|r| *r == reason)
        .map_or(0, |i| i as u8 + 1);
    let host = HOSTS
        .iter()
        .position(|s| text.contains(s))
        .map_or(0, |i| i as u8 + 1);
    (id, host)
}
fn packet(task: Option<&Snapshot>) -> [u8; 5] {
    let Some(t) = task else {
        return EVENTS
            .lock()
            .ok()
            .and_then(|v| v.iter().rev().find_map(|r| r.packet))
            .unwrap_or([0, 18, 0, 0, 0]);
    };
    use ylmcl_contract::DownloadKind::*;
    let kind = match t.task_kind() {
        Install => 1,
        Pack => 2,
        PackImport => 3,
        Resource => 4,
        ModUpdate => 5,
        Url => 6,
        Java => 7,
        Unknown => 0,
    };
    let code = t.error.as_ref().map_or(18, classify);
    let files = &t.execution.failed_files;
    let (mut why, host) = files
        .iter()
        .map(|f| cause(&f.message))
        .max_by_key(|(r, h)| (*r != 0, *h != 0))
        .unwrap_or_else(|| t.error.as_ref().map_or((0, 0), |e| cause(&e.message)));
    if why == 0 {
        use ylmcl_contract::CommandProblem::*;
        why = match t.error.as_ref().and_then(|e| e.problem.as_deref()) {
            Some(Archive | InvalidArchive) => 16,
            Some(Integrity) => 8,
            Some(AccessDenied) => 13,
            Some(StorageFull) => 14,
            _ => 0,
        };
    }
    [kind, code, why, host, files.len().min(64) as u8]
}

static PROFILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
pub fn profile(data: &std::path::Path) {
    let _ = PROFILE.set(data.to_owned());
}
static SENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn send(data: [u8; 5], w: &mut Window, cx: &mut App) {
    use std::sync::atomic::Ordering;
    if SENDING.swap(true, Ordering::Relaxed) {
        w.push_notification("正在发送反馈，请稍候。", cx);
        return;
    }
    w.push_notification("正在发送匿名反馈…", cx);
    let win = w.window_handle();
    cx.spawn(async move |cx| {
        let sent = cx
            .background_executor()
            .spawn(async move {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return false;
                };
                rt.block_on(async move {
                    let Ok(client) = reqwest::Client::builder()
                        .no_proxy()
                        .redirect(reqwest::redirect::Policy::none())
                        .timeout(std::time::Duration::from_secs(10))
                        .build()
                    else {
                        return false;
                    };
                    let Ok(mut res) = client
                        .post(
                            PROFILE
                                .get()
                                .and_then(|dir| {
                                    ylmcl_desktop_host::distribution::feedback_endpoint(dir)
                                })
                                .unwrap_or_else(|| {
                                    "https://ylmcl-feedback.sharplark4096.chatgpt.site/v1"
                                        .to_owned()
                                }),
                        )
                        .header("Content-Type", "application/json")
                        .body(format!("{data:?}"))
                        .send()
                        .await
                    else {
                        return false;
                    };
                    if res.status() != reqwest::StatusCode::OK {
                        return false;
                    }
                    let mut buf = Vec::new();
                    loop {
                        match res.chunk().await {
                            Ok(Some(c)) if c.len() + buf.len() <= 128 => buf.extend_from_slice(&c),
                            Ok(None) => {
                                return serde_json::from_slice::<serde_json::Value>(&buf)
                                    .is_ok_and(|v| v == serde_json::json!({"ok":true}));
                            }
                            _ => return false,
                        }
                    }
                })
            })
            .await;
        SENDING.store(false, Ordering::Relaxed);
        let msg = if sent {
            "已收到反馈，同类问题将合并统计。"
        } else {
            "未确认收到反馈。请稍后重试，或通过「诊断与反馈」导出日志。"
        };
        let _ = win.update(cx, |_, w, cx| w.push_notification(msg, cx));
    })
    .detach();
}
pub fn quick(task: Option<&Snapshot>) -> Button {
    let data = task.map(|t| packet(Some(t)));
    Button::new(if task.is_some() {
        "task-quick-feedback"
    } else {
        "quick-feedback"
    })
    .outline()
    .label("一键反馈")
    .on_click(move |_, w, cx| send(data.unwrap_or_else(|| packet(None)), w, cx))
}

struct Event {
    packet: Option<[u8; 5]>,
    local: String,
    public: Option<String>,
}
static EVENTS: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());

fn record(public: Option<String>, message: &str, packet: Option<[u8; 5]>) {
    let local = format!(
        "{} {} {}",
        chrono::Utc::now().format("%H:%M:%S"),
        public.as_deref().unwrap_or("host"),
        safe(message)
    );
    if let Ok(mut entries) = EVENTS.lock() {
        if entries.len() >= 128 {
            entries.pop_front();
        }
        entries.push_back(Event {
            local,
            public,
            packet,
        });
    }
}
fn safe(input: &str) -> String {
    if input.len() > 16384 {
        return "[过长的消息已省略]".into();
    }
    crate::log_copy::filtered(input)
        .chars()
        .take(1024)
        .collect()
}
fn observe(e: &CommandError, at: &'static std::panic::Location<'static>) {
    let module = at.file().rsplit(['\\', '/']).next().unwrap_or("unknown");
    let summary = format!(
        "{} {}:{} {}",
        e.code.as_str(),
        module,
        at.line(),
        category(&e.message)
    );
    let message = match e.code {
        ErrorCode::NetworkFailed
        | ErrorCode::SourceCooling
        | ErrorCode::InstallFailed
        | ErrorCode::JavaNotFound => &e.message,
        _ => "",
    };
    let (why, host) = cause(&e.message);
    record(Some(summary), message, Some([0, classify(e), why, host, 0]));
}
pub fn init() {
    ylmcl_contract::observe_errors(observe);
    ylmcl_storage::observe_diagnostics(|line| record(None, line, None));
}
pub fn update_error(text: &str) {
    let (why, host) = cause(text);
    record(
        Some(format!("update {}", category(text))),
        text,
        Some([8, 17, why, host, 0]),
    )
}

fn category(s: &str) -> &'static str {
    let s = s.to_ascii_lowercase();
    for (needle, name) in [
        ("invalid zip", "archive"),
        ("无法打开整合包", "archive"),
        ("http 403", "HTTP 403"),
        ("http 404", "HTTP 404"),
        ("http 429", "HTTP 429"),
        ("http 500", "HTTP 500"),
        ("http 502", "HTTP 502"),
        ("http 503", "HTTP 503"),
        ("http 504", "HTTP 504"),
        ("checksum", "checksum"),
        ("size mismatch", "size"),
        ("校验", "checksum"),
        ("timeout", "timeout"),
        ("timed out", "timeout"),
        ("超时", "timeout"),
        ("connection", "connection"),
        ("cooling", "cooldown"),
        ("denied", "access"),
        ("space", "storage"),
        ("签名", "signature"),
    ] {
        if s.contains(needle) {
            return name;
        }
    }
    "other"
}
fn failure(path: &str, message: &str) -> String {
    let path = path.replace('\\', "/");
    let area = if path.contains("/assets/objects/") {
        "asset"
    } else if path.contains("/libraries/") {
        "library"
    } else if path.contains("/versions/") {
        "version"
    } else {
        "file"
    };
    let host = [
        "resources.download.minecraft.net",
        "libraries.minecraft.net",
        "maven.fabricmc.net",
        "piston-data.mojang.com",
        "bmclapi2.bangbang93.com",
        "cdn.modrinth.com",
        "maven.minecraftforge.net",
    ]
    .into_iter()
    .find(|h| message.contains(h))
    .unwrap_or("other");
    format!("{area} {host} {}", category(message))
}
struct Report {
    public: String,
    local: String,
}
fn build(task: Option<&Snapshot>) -> Report {
    use std::fmt::Write;
    let mut public = format!(
        "YLMCL {VERSION} · {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let mut details = String::new();
    if let Some(t) = task {
        let code = t
            .error
            .as_ref()
            .map(|e| e.code.as_str())
            .unwrap_or("persistence");
        let files = &t.execution.failed_files;
        let _ = writeln!(
            public,
            "任务 {} · 第 {} 次尝试 · {code}\n已收 {:.1} MiB · 缓存命中 {}",
            t.task_kind().as_str(),
            t.attempt,
            t.network_bytes as f64 / 1048576.0,
            t.cache_hits
                .map(|n| format!("{n} 次"))
                .unwrap_or_else(|| "未记录".into())
        );
        if !files.is_empty() || t.execution.failed_files_dropped > 0 {
            let _ = writeln!(
                public,
                "未完成文件 {} 个",
                files.len() as u64 + t.execution.failed_files_dropped
            );
        }
        if let Some(e) = &t.error {
            use ylmcl_contract::CommandProblem::*;
            let reason = match e.problem.as_deref() {
                Some(Integrity) => "校验失败",
                Some(StorageFull) => "磁盘空间不足",
                Some(AccessDenied) => "权限不足",
                Some(Archive | InvalidArchive) => "压缩包异常",
                Some(ResourceConflict { .. }) => "资源冲突",
                _ => category(&e.message),
            };
            if reason != "other" {
                let _ = writeln!(public, "原因 {reason}");
            }
        }
        let mut groups = std::collections::BTreeMap::new();
        for f in files {
            *groups.entry(failure(&f.path, &f.message)).or_insert(0) += 1;
            let name = f.path.rsplit(['\\', '/']).next().unwrap_or("");
            let _ = writeln!(details, "{}  {}", safe(name), safe(&f.message));
        }
        for (reason, count) in groups.into_iter().take(12) {
            let _ = writeln!(public, "{count} × {reason}");
        }
        if let Some(e) = &t.error {
            let _ = writeln!(details, "{}", safe(&e.message));
        }
        if let Some(e) = &t.persistence_error {
            let _ = writeln!(details, "{}", safe(e));
        }
        for stage in &t.stages {
            let amount = stage
                .completed
                .zip(stage.total)
                .map(|(a, b)| format!(" {a}/{b}"))
                .unwrap_or_default();
            let _ = writeln!(details, "{} {:?}{amount}", safe(&stage.id), stage.state);
        }
    }
    if let Ok(events) = EVENTS.lock() {
        if task.is_none() {
            for line in events
                .iter()
                .rev()
                .filter_map(|e| e.public.as_ref())
                .take(10)
            {
                let _ = writeln!(public, "{line}");
            }
        }
        details.push_str("\n本次运行最近的诊断事件（UTC，可能包含其他操作和已恢复的错误）\n");
        for e in events.iter() {
            let _ = writeln!(details, "{}", e.local);
        }
    }
    let local = format!("{public}\n{details}");
    Report { public, local }
}
fn issue_url(summary: &str) -> String {
    let mut url = reqwest::Url::parse("https://github.com/swild1027/YLMCL/issues/new").unwrap();
    url.query_pairs_mut()
        .append_pair("title", &format!("[反馈] YLMCL {VERSION} "))
        .append_pair(
            "body",
            &format!("操作步骤和实际现象（请补充）\n\n\n诊断摘要\n~~~\n{summary}~~~\n"),
        );
    url.into()
}
fn save(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
fn export(report: Arc<Report>, w: &mut Window, cx: &mut App) {
    let dir = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let picker = cx.prompt_for_new_path(
        &dir,
        Some(&format!(
            "YLMCL-{}.txt",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        )),
    );
    let win = w.window_handle();
    cx.spawn(async move |cx| {
        let msg = match picker.await {
            Ok(Ok(Some(mut path))) => {
                path.set_extension("txt");
                match cx
                    .background_executor()
                    .spawn(async move { save(&path, &report.local) })
                    .await
                {
                    Ok(()) => "诊断日志已保存。分享前请检查个人信息。",
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        "文件已存在，请换一个文件名。"
                    }
                    Err(_) => "保存失败，请换一个可写入的文件夹。",
                }
            }
            Ok(Ok(None)) => return,
            _ => "无法打开保存窗口。",
        };
        let _ = win.update(cx, |_, w, cx| w.push_notification(msg, cx));
    })
    .detach();
}
pub fn button(task: Option<&Snapshot>) -> Button {
    let task = task.cloned();
    Button::new(if task.is_some() {
        "task-report"
    } else {
        "launcher-report"
    })
    .outline()
    .label("诊断与反馈")
    .on_click(move |_, w, cx| {
        let report = Arc::new(build(task.as_ref()));
        w.open_dialog(cx, move |d, _, cx| {
            let file = report.clone();
            let link = issue_url(&report.public);
            let summary = report.public.clone();
            d.title("诊断与反馈")
                .w(px(655.))
                .child("如需补充说明，可在 GitHub 公开提交下方摘要。请先检查内容。")
                .child(
                    div()
                        .id("public-report")
                        .max_h(px(165.))
                        .overflow_y_scroll()
                        .text_sm()
                        .child(summary.clone()),
                )
                .child(
                    crate::ui::row()
                        .flex_wrap()
                        .child(
                            Button::new("report-github")
                                .primary()
                                .label("在 GitHub 补充说明")
                                .on_click(move |_, _, cx| cx.open_url(&link)),
                        )
                        .child(
                            Button::new("report-copy")
                                .outline()
                                .label("复制摘要")
                                .on_click(move |_, w, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        summary.clone(),
                                    ));
                                    w.push_notification("已复制诊断摘要", cx)
                                }),
                        ),
                )
                .child(crate::ui::note(
                    "以下详细日志仅供本机查看和导出，可能含文件名、路径等信息。不会随摘要发送。",
                    cx,
                ))
                .child(
                    div()
                        .id("local-report")
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .text_sm()
                        .child(report.local.clone()),
                )
                .child(
                    crate::ui::row()
                        .child(
                            Button::new("save-report")
                                .outline()
                                .label("导出详细日志")
                                .on_click(move |_, w, cx| export(file.clone(), w, cx)),
                        )
                        .child(
                            Button::new("report-done")
                                .outline()
                                .label("关闭")
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        ),
                )
        });
    })
}

#[cfg(test)]
mod tests {
    use super::{failure, issue_url, save};
    #[test]
    fn public_fields_are_fixed_and_export_never_replaces_files() {
        assert_eq!(
            super::cause("HTTP 403 https://cdn.modrinth.com/a?token=secret"),
            (1, 6)
        );
        assert_eq!(super::cause("private server.example/user/123"), (0, 0));
        let label = failure(
            "C:/Users/private/assets/objects/00/abc",
            "HTTP 403 https://cdn.modrinth.com/a?token=secret",
        );
        assert_eq!(label, "asset cdn.modrinth.com HTTP 403");
        let url = issue_url(&label);
        assert!(!url.contains("secret") && !url.contains("private"));
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("report.txt");
        save(&p, "first").unwrap();
        assert!(save(&p, "second").is_err());
        assert_eq!(std::fs::read_to_string(p).unwrap(), "first");
    }
}
