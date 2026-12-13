use super::*;
use std::io::{BufReader, Seek};
pub(super) type Archive = zip::ZipArchive<BufReader<fs::File>>;
pub(super) fn open(p: &Path) -> Result<fs::File> {
    if !plain(p)?.is_file() {
        return Err("来源不是普通文件".into());
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1);
    }
    opts.open(p).map_err(err)
}
pub(super) fn metadata(
    p: &Path,
    scan: &mut Scan,
    file: Option<&mut fs::File>,
    confirm: bool,
) -> Result<()> {
    let parent = p.parent().ok_or("缺少来源目录")?;
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("文件名编码无效")?;
    for index in ["backups.json5", "backups.json"] {
        let path = parent.join(index);
        if !path.try_exists().map_err(err)? {
            continue;
        }
        let f = open(&path)?;
        if f.metadata().map_err(err)?.len() > 16 << 20 {
            return Err("备份索引过大，无法核实完成状态".into());
        }
        let mut s = String::new();
        f.take((16 << 20) + 1).read_to_string(&mut s).map_err(err)?;
        let doc: serde_json::Value = if index.ends_with('5') {
            json5::from_str(&s).map_err(|_| "备份 JSON5 索引无效")?
        } else {
            serde_json::from_str(&s).map_err(|_| "备份 JSON 索引无效")?
        };
        let old = doc.get("backups").is_some();
        let Some(rows) = (if old {
            doc["backups"].as_array()
        } else {
            doc.as_array()
        }) else {
            continue;
        };
        let mut matches = rows.iter().filter(|row| {
            row[if old { "backupLocation" } else { "file" }]
                .as_str()
                .is_some_and(|p| {
                    p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next() == Some(name)
                })
        });
        let Some(row) = matches.next() else { continue };
        if matches.next().is_some() {
            return Err("同名来源记录不唯一，请核对原索引".into());
        }
        if row[if old { "complete" } else { "success" }] != true {
            return Err("来源索引没有报告成功，拒绝当作完整归档".into());
        }
        let method = row[if old {
            "backupFormat"
        } else {
            "archival_plugin"
        }]
        .as_str()
        .unwrap_or("");
        let supported = match (old, method) {
            (true, "DIRECTORY") | (false, "ftbbackups3:filecopy") => file.is_none(),
            (true, "ZIP") | (false, "ftbbackups3:zip") => {
                file.is_some() && name.to_ascii_lowercase().ends_with(".zip")
            }
            (true, "ZSTD") => file.is_some() && name.to_ascii_lowercase().ends_with(".tar.zst"),
            _ => false,
        };
        if !supported {
            return Err(format!("备份索引方法与来源不符或不支持：{method}"));
        }
        let mut checked = false;
        if let Some(f) = file {
            if row["size"].as_u64() != Some(f.metadata().map_err(err)?.len()) {
                return Err("归档长度与 FTB 索引不符".into());
            }
            if old && !confirm {
                let mut sha = sha1::Sha1::new();
                io::copy(f, &mut sha).map_err(err)?;
                f.rewind().map_err(err)?;
                if !row["sha1"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&format!("{:x}", sha.finalize())))
                {
                    return Err("FTB 2 归档摘要与索引不符".into());
                }
                checked = true;
            }
        }
        scan.index = Some(format!(
            "{:x}",
            sha2::Sha256::digest(serde_json::to_vec(row).map_err(err)?)
        ));
        scan.producer = format!("FTB Backups {} · {method}", if old { 2 } else { 3 });
        scan.completion = if checked {
            "索引完成、大小和 SHA-1 匹配"
        } else {
            "同名索引报告成功，未证明同一代内容"
        }
        .into();
        scan.time = row[if old { "createTime" } else { "time" }].as_u64();
        scan.world = row[if old { "worldName" } else { "world_name" }]
            .as_str()
            .map(str::to_owned);
        break;
    }
    Ok(())
}
pub(super) fn su(data: &[u8], scan: &mut Scan) -> Result<()> {
    let s = std::str::from_utf8(data).map_err(err)?;
    let mut map = BTreeMap::new();
    for l in s.lines().filter(|l| !l.starts_with('#')) {
        if let Some((k, v)) = l.split_once('=') {
            if map.insert(k, v).is_some() {
                return Err("SU 元数据重复".into());
            }
        }
    }
    let id = *map.get("worldId").ok_or("缺少 SU 世界编号")?;
    if map.get("version") != Some(&"1")
        || !matches!(map.get("customName"), Some(&"true" | &"false"))
        || id.len() != 36
        || !id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err("SU 元数据不符合已知版本".into());
    }
    scan.producer = "ServerUtilities · v1 元数据".into();
    scan.completion = "有 SU 归档属性，未证明所有区块或异步写入完成".into();
    scan.time = Some(
        map.get("createdAt")
            .ok_or("缺少 SU 时间")?
            .parse()
            .map_err(err)?,
    );
    scan.world = Some(id.into());
    Ok(())
}
fn fingerprint(f: &mut fs::File) -> Result<String> {
    f.rewind().map_err(err)?;
    let mut sha = sha2::Sha256::new();
    io::copy(f, &mut sha).map_err(err)?;
    f.rewind().map_err(err)?;
    Ok(format!("{:x}", sha.finalize()))
}
pub(super) fn checked_zip(path: &Path, proof: &Provenance) -> Result<Archive> {
    let mut f = open(path)?;
    let mut meta = Scan::default();
    metadata(path, &mut meta, Some(&mut f), true)?;
    if meta.index != proof.index_hash {
        return Err("来源记录已变化，请重新验证".into());
    }
    if fingerprint(&mut f)? != proof.source_hash {
        return Err("预览后归档已变化".into());
    }
    zip::ZipArchive::new(BufReader::new(f)).map_err(err)
}
fn clean(raw: &str) -> Result<String> {
    let path = raw.replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    let name = path.strip_suffix('/').unwrap_or(path);
    valid(name)?;
    Ok(name.into())
}
pub(super) fn zip(reference: &Reference, scan: &mut Scan) -> Result<String> {
    let mut file = open(&reference.path)?;
    metadata(&reference.path, scan, Some(&mut file), false)?;
    let id = fingerprint(&mut file)?;
    let mut archive = zip::ZipArchive::new(BufReader::new(file)).map_err(err)?;
    if archive.len() > ENTRIES
        || archive.has_duplicate_names()
        || archive.has_overlapping_files().map_err(err)?
    {
        return Err("ZIP 有重复、重叠或过多条目".into());
    }
    let mut explicit = BTreeSet::new();
    for i in 0..archive.len() {
        let mut item = archive.by_index(i).map_err(err)?;
        if item.encrypted()
            || item.is_symlink()
            || !matches!(
                item.unix_mode().unwrap_or(0) & 0o170000,
                0 | 0o100000 | 0o040000
            )
        {
            return Err("不能读取链接、加密或特殊条目".into());
        }
        let raw = item.name().map_err(err)?;
        if raw == "./" && item.is_dir() {
            continue;
        }
        let name = clean(&raw)?;
        if !explicit.insert(name.to_lowercase()) {
            return Err("ZIP 包含路径别名".into());
        }
        if item.is_dir() {
            scan.directory(&name)?;
            continue;
        }
        if name == "textile_status.data" {
            scan.producer = "Textile Backup · 状态文件".into();
            scan.completion = "未反序列化 Java 状态，损坏项与生产者结果未知".into()
        }
        scan.file(&name, item.size(), Some(i), |out| {
            io::copy(&mut item, out).map(|_| ()).map_err(err)
        })?;
    }
    if scan.producer.is_empty() {
        scan.producer = "通用 ZIP · 生产者未知".into()
    }
    Ok(id)
}
pub(super) fn folder(reference: &Reference, scan: &mut Scan) -> Result<String> {
    let root = &reference.path;
    if !plain(root)?.is_dir() {
        return Err("目录已变化".into());
    }
    metadata(root, scan, None, false)?;
    let mut locks = Vec::new();
    let mut pending = vec![root.clone()];
    while let Some(dir) = pending.pop() {
        if !plain(&dir)?.is_dir() {
            return Err("目录已变化".into());
        }
        if dir.join("level.dat").is_file() && dir.join("session.lock").try_exists().map_err(err)? {
            let file = open(&dir.join("session.lock"))?;
            file.try_lock_shared()
                .map_err(|_| "世界在使用，请选择已完成的备份目录")?;
            locks.push(file);
        }
        for item in fs::read_dir(&dir).map_err(err)? {
            let p = item.map_err(err)?.path();
            let name = p
                .strip_prefix(root)
                .map_err(err)?
                .to_str()
                .ok_or("文件名不可表示")?
                .replace('\\', "/");
            let m = plain(&p)?;
            if m.is_dir() {
                scan.directory(&name)?;
                pending.push(p)
            } else {
                scan.file(&name, m.len(), None, |out| {
                    io::copy(&mut open(&p)?, out).map(|_| ()).map_err(err)
                })?;
            }
        }
    }
    Ok(String::new())
}
pub(super) fn tar(reference: &Reference, scan: &mut Scan) -> Result<String> {
    let mut f = open(&reference.path)?;
    metadata(&reference.path, scan, Some(&mut f), false)?;
    let id = fingerprint(&mut f)?;
    let name = reference.label.to_lowercase();
    let input: Box<dyn Read> = if name.ends_with(".gz") || name.ends_with(".tgz") {
        Box::new(flate2::read::MultiGzDecoder::new(f))
    } else if name.ends_with(".bz2") {
        Box::new(bzip2::read::MultiBzDecoder::new(f))
    } else if name.ends_with(".lz4") {
        Box::new(lz4_flex::frame::FrameDecoder::new(f))
    } else if name.ends_with(".zst") {
        let mut d = zstd::Decoder::new(f).map_err(err)?;
        d.window_log_max(27).map_err(err)?;
        Box::new(d)
    } else {
        Box::new(f)
    };
    let mut archive = tar::Archive::new(input.take(MAX + (512 << 20)));
    for item in archive.entries().map_err(err)? {
        let mut entry = item.map_err(err)?;
        let raw = entry.path_bytes();
        if raw.as_ref() == b"./" && entry.header().entry_type().is_dir() {
            continue;
        }
        let n = clean(std::str::from_utf8(&raw).map_err(err)?)?;
        let ty = entry.header().entry_type();
        if ty.is_dir() {
            scan.directory(&n)?
        } else if ty.is_file() {
            if n == "textile_status.data" {
                scan.producer = "Textile Backup · 状态文件".into()
            }
            scan.file(&n, entry.size(), None, |out| {
                io::copy(&mut entry, out).map(|_| ()).map_err(err)
            })?
        } else {
            return Err("TAR 包含链接或特殊文件".into());
        }
    }
    let mut rest = archive.into_inner();
    let mut buf = [0; 8192];
    let mut zeros = 0;
    loop {
        let n = rest.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        if buf[..n].iter().any(|b| *b != 0) {
            return Err("TAR 尾部有额外内容".into());
        }
        zeros += n;
    }
    if zeros < 512 || rest.limit() == 0 {
        return Err("TAR 结束标记不完整或超限".into());
    }
    Ok(id)
}
