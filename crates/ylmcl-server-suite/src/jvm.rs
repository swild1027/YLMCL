pub(crate) use ylmcl_contract::server_jvm::options;

use crate::preferences::Preferences;
use ylmcl_core::jvm::{conflicting_collectors, heap_bytes, initial_heap, lower_bound};
use ylmcl_orchestrator::java_tuning::{self, Tuning};

pub struct Plan {
    pub target: Vec<String>,
    pub identity: serde_json::Value,
    // The first stock_count entries are observed, not emitted a second time.
    pub stock_count: Option<usize>,
    pub options: Vec<String>,
}

pub fn plan(root: &std::path::Path, jar: &str, prefs: &Preferences) -> Result<Plan, String> {
    let crate::modpacks::Entry {
        target,
        stock,
        identity,
    } = crate::modpacks::arguments(root, jar)?;
    let stock_count = stock.as_ref().map(Vec::len);
    let options = compose(stock.unwrap_or_default(), prefs)?;
    Ok(Plan {
        identity,
        target,
        stock_count,
        options,
    })
}

impl Plan {
    pub fn append_options(&self, cmd: &mut std::process::Command) {
        if self.stock_count.is_some() {
            // Java owns quoting, path escapes and comments in the author's file.
            cmd.arg("@user_jvm_args.txt");
        }
        cmd.args(&self.options[self.stock_count.unwrap_or_default()..]);
    }

    pub fn tune(&mut self, java: &std::path::Path) -> Tuning {
        // Only a stock initial size is eligible for an opt-in reduction.
        // Keep a hand-written floor and never apply half a profile when
        // the VM or the other options require fallback.
        let before = self.options.len();
        if let Some(n) = self.stock_count {
            let stock_start = self.options[..n]
                .iter()
                .rev()
                .find_map(|s| initial_heap(s))
                .and_then(|s| heap_bytes(s).ok());
            if stock_start.is_some_and(|v| v > 512 << 20)
                && !self.options[n..].iter().any(|a| initial_heap(a).is_some())
                // -Xms sets both InitialHeapSize and MinHeapSize.
                && !self.options.iter().any(|a| a.starts_with("-XX:MinHeapSize="))
            {
                self.options.push("-Xms512M".into());
            }
        }
        let outcome = java_tuning::apply(java, &mut self.options);
        if outcome != Tuning::Balanced {
            self.options.truncate(before);
        }
        outcome
    }
}

fn compose(mut stock: Vec<String>, prefs: &Preferences) -> Result<Vec<String>, String> {
    let mut panel = prefs.jvm_options()?;
    let author_max = crate::duty::heap(&stock);
    if author_max.is_some() && !prefs.explicit_heap && panel == ["-Xmx1024M"] {
        panel.clear();
    }
    let max = crate::duty::heap(&panel)
        .or(author_max)
        .map(heap_bytes)
        .transpose()?;
    let author_start = lower_bound(stock.iter().map(String::as_str))?;
    if let Some(max) = max {
        let manual_start = panel.iter().any(|s| initial_heap(s).is_some());
        // A player ceiling beats a larger inherited floor even with tuning off.
        if !manual_start && author_start.is_some_and(|n| n > max) {
            let floor = max.min(512 << 20);
            if let Some(min) = stock
                .iter()
                .chain(&panel)
                .rev()
                .find_map(|a| a.strip_prefix("-XX:MinHeapSize="))
            {
                panel.push(format!(
                    "-XX:InitialHeapSize={}",
                    floor.max(heap_bytes(min)?)
                ));
            } else {
                panel.push(format!("-Xms{floor}"));
            }
        }
    }
    stock.extend(panel);
    if let (Some(min), Some(max)) = (lower_bound(stock.iter().map(String::as_str))?, max) {
        if min > max {
            return Err("最小堆或初始堆超过服务端最大堆，请调整启动参数。".into());
        }
    }
    if conflicting_collectors(stock.iter().map(String::as_str)) {
        return Err("服务端参数文件和启动设置选择了不同的垃圾收集器，请只保留一种。".into());
    }
    Ok(stock)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_ceiling_is_not_shadowed_by_placeholder_or_allowed_to_override_user() {
        let mut p = Preferences::default();
        let opts = || options("-Xms8G -Xmx12G -Dabc=1").unwrap();
        assert_eq!(compose(opts(), &p).unwrap(), opts());
        p.jvm_args = Some("-Xmx6G".into());
        let args = compose(opts(), &p).unwrap();
        assert_eq!(crate::duty::heap(&args), Some("6G"));
        assert_eq!(args.last().unwrap(), "-Xms536870912");
        p.jvm_args = Some("-XX:+UseZGC".into());
        assert!(compose(options("-XX:+UseG1GC").unwrap(), &p).is_err());
        p.jvm_args = Some("-Xms2G -Xmx6G".into());
        p.jvm_policy.smart = true;
        assert_eq!(compose(opts(), &p).unwrap().last().unwrap(), "-Xmx6G");
    }

    #[test]
    #[ignore = "requires a real HotSpot 17+ executable in YLMCL_TUNING_JAVA"]
    fn real_stock_file_and_panel_share_effective_heap() {
        let java = std::path::PathBuf::from(std::env::var_os("YLMCL_TUNING_JAVA").unwrap());
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let file = "libraries/net/minecraftforge/forge/1.20.1-47.4.0/win_args.txt";
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "-version").unwrap();
        std::fs::write(
            root.join("run.bat"),
            format!("@echo off\njava @user_jvm_args.txt @{file} %*\npause\n"),
        )
        .unwrap();
        let raw = "# local pack\n-Xms3G -Xmx4G -XX:+PrintCommandLineFlags\n";
        std::fs::write(root.join("user_jvm_args.txt"), raw).unwrap();
        let mut prefs = Preferences::default();
        prefs.jar = crate::modpacks::stock_loader(root).unwrap().entry;
        assert_eq!(prefs.editor_args(root), "-Xmx4G");
        prefs.jvm_args = Some("-Xmx2048M".into());
        let mut plan = plan(root, &prefs.jar, &prefs).unwrap();
        assert_eq!(plan.tune(&java), Tuning::Balanced);
        let mut cmd = std::process::Command::new(&java);
        plan.append_options(&mut cmd);
        let output = cmd.current_dir(root).args(plan.target).output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8_lossy(&output.stdout);
        for f in [
            "-XX:InitialHeapSize=536870912",
            "-XX:MaxHeapSize=2147483648",
            "-XX:+UseG1GC",
        ] {
            assert!(text.split_ascii_whitespace().any(|s| s == f), "{f}");
        }
        assert_eq!(
            std::fs::read_to_string(root.join("user_jvm_args.txt")).unwrap(),
            raw
        );
        prefs.jvm_args = Some("-XX:MinHeapSize=640M -Xmx4G".into());
        let mut manual = self::plan(root, &prefs.jar, &prefs).unwrap();
        assert_eq!(manual.tune(&java), Tuning::Balanced);
        let mut cmd = std::process::Command::new(&java);
        manual.append_options(&mut cmd);
        let output = cmd.current_dir(root).args(manual.target).output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout)
            .split_ascii_whitespace()
            .any(|s| s == "-XX:MinHeapSize=671088640"));
    }

    #[test]
    fn option_tokens_keep_windows_paths_and_quoted_values() {
        assert_eq!(
            options(r#"-Xms2G -Xmx4096m "-Dtest=C:\Server Files\pack" --add-opens java.base/java.lang=ALL-UNNAMED"#).unwrap(),
            ["-Xms2G", "-Xmx4096m", "-Dtest=C:\\Server Files\\pack", "--add-opens", "java.base/java.lang=ALL-UNNAMED"],
        );
        assert!(options(r#"-Dquote="with \"quotes\"""#).is_ok());
        assert!(options(r#"-Dquote="never closed"#).is_err());
        assert!(options("-Xms4G -Xmx1024M").is_err());
        assert!(options("-Xmx2Q").is_err());
        assert!(options("-Xmx2G -jar wrong.jar").is_err());
        assert!(options("@other.params").is_err());
    }
}
