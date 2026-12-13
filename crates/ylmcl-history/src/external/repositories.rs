//! Read immutable objects. Never checkout, invoke filters, fetch or write refs.
use super::*;
use rustic_core::repofile::{Node, NodeType};
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
};
fn command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(name);
        }
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .args([
            "--no-pager",
            "--no-replace-objects",
            "--no-lazy-fetch",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
            "--git-dir",
        ])
        .arg(dir)
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    cmd
}
fn contents(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut p = command(dir)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "需要支持本地对象读取的 Git CLI")?;
    let mut bytes = vec![];
    let r = p
        .stdout
        .take()
        .unwrap()
        .take((64 << 20) + 1)
        .read_to_end(&mut bytes);
    if !p.wait().map_err(err)?.success() || bytes.len() > 64 << 20 {
        return Err("Git 读取失败、缺少对象或清单超限".into());
    }
    r.map_err(err)?;
    Ok(bytes)
}
fn oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn git(root: &Path) -> Result<Vec<Reference>> {
    let dir = if root.join(".git").try_exists().map_err(err)? {
        root.join(".git")
    } else {
        root.into()
    };
    if !dir.is_absolute()
        || !plain(&dir)?.is_dir()
        || !plain(&dir.join("HEAD"))?.is_file()
        || !plain(&dir.join("objects"))?.is_dir()
    {
        return Err("请选择本地 Git 仓库".into());
    }
    let bytes = contents(
        &dir,
        &[
            "log",
            "--all",
            "--date-order",
            "--format=%H %cI",
            "--max-count=2000",
        ],
    )?;
    std::str::from_utf8(&bytes)
        .map_err(err)?
        .lines()
        .map(|l| {
            let (id, date) = l.split_once(' ').ok_or("提交无效")?;
            if !oid(id) {
                return Err("提交编号无效".into());
            }
            Ok(Reference {
                path: dir.clone(),
                kind: Kind::Git(id.into()),
                label: format!("{date} · {}", &id[..12]),
                hint: "Git · 本地提交".into(),
                blocked: None,
                location: Location::External {
                    provider: "git".into(),
                    reference: id.into(),
                },
            })
        })
        .collect()
}
fn lfs(dir: &Path, name: &str, b: &[u8], scan: &mut Scan) -> Result<()> {
    let p = std::str::from_utf8(b).map_err(err)?;
    let hash = p
        .lines()
        .find_map(|l| l.strip_prefix("oid sha256:"))
        .filter(|h| h.len() == 64 && oid(h))
        .ok_or("LFS 指针摘要无效")?;
    let len = p
        .lines()
        .find_map(|l| l.strip_prefix("size "))
        .and_then(|v| v.parse().ok())
        .ok_or("LFS 指针大小无效")?;
    let mut path = dir.to_owned();
    for component in ["lfs", "objects", &hash[..2], &hash[2..4], hash] {
        path.push(component);
        plain(&path).map_err(|_| "缺少本地 LFS 对象，未联网或提取指针")?;
    }
    scan.file(name, len, None, |out| {
        io::copy(&mut archive::open(&path)?, out)
            .map(|_| ())
            .map_err(err)
    })?;
    if scan.hashes.get(name).is_none_or(|s| s != hash) {
        return Err("LFS 数据不完整".into());
    }
    Ok(())
}
fn verify_blob(id: &str, length: u64, mut body: impl Read, output: &mut impl Write) -> Result<()> {
    let mut hash: Box<dyn sha2::digest::DynDigest> = if id.len() == 40 {
        Box::new(sha1::Sha1::new())
    } else {
        Box::new(sha2::Sha256::new())
    };
    hash.update(format!("blob {length}\0").as_bytes());
    let mut buf = [0; 65536];
    loop {
        let n = body.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        output.write_all(&buf[..n]).map_err(err)?;
    }
    if hash
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        != id
    {
        return Err("Git 文件内容与对象编号不匹配".into());
    }
    Ok(())
}
pub(super) fn read_git(dir: &Path, commit: &str, scan: &mut Scan) -> Result<String> {
    let list = contents(dir, &["ls-tree", "-r", "-z", commit])?;
    let mut proc = command(dir)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let result: Result<()> = (|| {
        let mut stdin = proc.stdin.take().unwrap();
        let mut stdout = BufReader::new(proc.stdout.take().unwrap());
        for row in list.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let (info, path) = std::str::from_utf8(row)
                .map_err(err)?
                .split_once('\t')
                .ok_or("无效 Git 文件名")?;
            valid(path)?;
            let mut tokens = info.split_whitespace();
            if !matches!(tokens.next(), Some("100644" | "100755")) || tokens.next() != Some("blob")
            {
                return Err("不展开 Git 链接或子模块".into());
            }
            let id = tokens.next().filter(|s| oid(s)).ok_or("无效对象")?;
            writeln!(stdin, "{id}").map_err(err)?;
            let mut line = String::new();
            stdout.read_line(&mut line).map_err(err)?;
            let length: u64 = line
                .trim()
                .strip_prefix(&format!("{id} blob "))
                .and_then(|v| v.parse().ok())
                .filter(|n| *n <= MAX)
                .ok_or("缺少 Git 对象或文件过大")?;
            let body = stdout.by_ref().take(length);
            if length <= 1024 {
                let mut data = vec![];
                verify_blob(id, length, body, &mut data)?;
                if data.starts_with(b"version https://git-lfs.github.com/spec/v1") {
                    lfs(dir, path, &data, scan)?;
                } else {
                    scan.file(path, length, None, |out| out.write_all(&data).map_err(err))?;
                }
            } else if path
                .rsplit('/')
                .next()
                .is_some_and(|v| v.eq_ignore_ascii_case("session.lock"))
            {
                verify_blob(id, length, body, &mut io::sink())?;
            } else {
                let mut body = body;
                scan.file(path, length, None, |out| {
                    verify_blob(id, length, &mut body, out)
                })?;
            }
            let mut lf = [0];
            stdout.read_exact(&mut lf).map_err(err)?;
            if lf != [10] {
                return Err("Git 输出不完整".into());
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = proc.kill();
    }
    let status = proc.wait().map_err(err)?;
    result?;
    if !status.success() {
        return Err("Git 对象读取中断".into());
    }
    scan.completion = "按提交读取，不含工作区改动；不证明游戏保存状态".into();
    Ok(commit.into())
}
fn open_repo(path: &Path, pw: &str) -> Result<Repository<OpenStatus>> {
    if !path.is_absolute() || !plain(path)?.is_dir() {
        return Err("请选择本地 Restic 仓库".into());
    }
    for name in ["config", "keys", "snapshots", "data", "index"] {
        plain(&path.join(name))?;
    }
    unlock(path, pw)
}
pub fn restic(path: &Path, pw: &str) -> Result<Vec<Reference>> {
    let repo = open_repo(path, pw)?;
    let mut snaps = repo.get_all_snapshots().map_err(err)?;
    snaps.sort_by_key(|s| std::cmp::Reverse(s.time.timestamp()));
    Ok(snaps
        .into_iter()
        .filter(|s| !s.label.starts_with("ylmcl-player-draft:"))
        .map(|s| {
            let id = s.id.to_hex().to_string();
            Reference {
                label: format!("{} · {} · {}", s.time.timestamp(), &id[..12], s.label),
                path: path.into(),
                hint: "Restic / Rustic · 外部快照".into(),
                kind: Kind::Restic(id.clone()),
                blocked: None,
                location: Location::External {
                    provider: "restic".into(),
                    reference: format!("{}:{id}", repo.config().id.to_hex().as_str()),
                },
            }
        })
        .collect())
}
pub(super) fn read_restic(path: &Path, id: &str, pw: &str, scan: &mut Scan) -> Result<String> {
    let repo = open_repo(path, pw)?.to_indexed().map_err(err)?;
    let snapshot = repo.get_snapshot_from_str(id, |_| true).map_err(err)?;
    let root = Node {
        node_type: NodeType::Dir,
        subtree: Some(snapshot.tree),
        ..Default::default()
    };
    for item in repo
        .ls(&root, &LsOptions::default().recursive(true))
        .map_err(err)?
    {
        let (p, n) = item.map_err(err)?;
        if p.as_os_str().is_empty() {
            continue;
        }
        let name = p.to_str().ok_or("快照路径无法表示")?.replace('\\', "/");
        if n.is_dir() {
            scan.directory(&name)?
        } else if n.is_file() {
            scan.file(&name, n.meta.size, None, |out| {
                repo.dump(&n, out).map_err(err)
            })?
        } else {
            return Err("快照含特殊文件，未提取".into());
        }
    }
    scan.completion = "仅核对所选快照的可读取内容，不代表全仓校验".into();
    Ok(format!("{}:{id}", repo.config().id.to_hex().as_str()))
}
