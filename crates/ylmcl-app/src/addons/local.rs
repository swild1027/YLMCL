use super::{
    destination, error, invalid, stream_material, LocalAddonSource, Material, Members, Prepared,
    MAX_BYTES, MAX_PATHS,
};
use std::{
    fs,
    io::{self, BufWriter, Read, Write},
    path::Path,
};
use ylmcl_contract::CommandError;
use ylmcl_orchestrator::zip::PackArchive;
use ylmcl_storage::deployment::CheckedFile;

/// A folder or a ZIP with a single wrapper needs one portable pack root.
/// The review owns only content evidence. The write streams straight into
/// the unpublished ZIP and must reproduce that same set of files.
pub(crate) struct PackTree {
    source: LocalAddonSource,
    prefix: String,
    members: Members,
}

impl PackTree {
    pub(crate) fn inspect(
        path: &Path,
        wrapper: &str,
    ) -> Result<(Self, Option<Vec<u8>>), CommandError> {
        let source = LocalAddonSource {
            path: path.into(),
            target: "contents".into(),
            unpack_zip: !wrapper.is_empty(),
        };
        let prefix = format!("contents/{wrapper}");
        let header = format!("{prefix}pack.mcmeta");
        let mut meta = None;
        let mut buffer = vec![0; 128 * 1024];
        let members = read_source(&source, |key, input, size| {
            if !key.starts_with(&prefix) {
                return Err(invalid(
                    "压缩包包含多个目录，请把需要的资源文件夹单独拖入。",
                ));
            }
            if key == header && size <= 1 << 20 {
                stream_material(
                    input,
                    meta.insert(Vec::with_capacity(size as usize)),
                    size,
                    &mut buffer,
                )
            } else {
                stream_material(input, &mut io::sink(), size, &mut buffer)
            }
        })?;
        Ok((
            Self {
                source,
                prefix,
                members,
            },
            meta,
        ))
    }

    pub(crate) fn write_zip(&self, output: &mut fs::File) -> Result<(), CommandError> {
        let mut zip = zip::ZipWriter::new(BufWriter::with_capacity(128 * 1024, output));
        let mut buffer = vec![0; 128 * 1024];
        let changed = || invalid("资源内容已变化，未导入。请重新拖入。");
        let current = read_source(&self.source, |key, input, size| {
            let expected = self
                .members
                .get(key)
                .filter(|m| m.size == size)
                .ok_or_else(changed)?;
            let name = key.strip_prefix(&self.prefix).ok_or_else(changed)?;
            zip.start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .map_err(error)?;
            let actual = stream_material(input, &mut zip, size, &mut buffer)?;
            if &actual != expected {
                return Err(changed());
            }
            Ok(actual)
        })?;
        if current.len() != self.members.len() {
            return Err(changed());
        }
        zip.finish().map_err(error)?.flush().map_err(error)
    }
}

pub(super) fn prepare(
    source: Option<&LocalAddonSource>,
    stage: bool,
) -> Result<Prepared, CommandError> {
    let Some(source) = source else {
        return Ok(Prepared::default());
    };
    // A preview has no publisher and needs no expanded staging tree.
    let mut content = Prepared {
        scratch: stage.then(tempfile::tempdir).transpose().map_err(error)?,
        ..Prepared::default()
    };
    let mut buffer = vec![0; 128 * 1024];
    let mut serial = 0;
    content.members = read_source(source, |_, input, size| {
        let Some(dir) = &content.scratch else {
            return stream_material(input, &mut io::sink(), size, &mut buffer);
        };
        serial += 1;
        let part = dir.path().join(serial.to_string());
        let mut out = fs::File::create_new(&part).map_err(error)?;
        let material = stream_material(input, &mut out, size, &mut buffer)?;
        out.flush().map_err(error)?;
        content.files.entry(material.clone()).or_insert(part);
        Ok(material)
    })?;
    Ok(content)
}

/// One path policy and one byte budget for review, packing and add-on staging.
fn read_source(
    source: &LocalAddonSource,
    mut consume: impl FnMut(&str, &mut dyn Read, u64) -> Result<Material, CommandError>,
) -> Result<Members, CommandError> {
    let input = &source.path;
    if !input.is_absolute() {
        return Err(invalid("请选择本机文件、目录或 ZIP。"));
    }
    let metadata = fs::symlink_metadata(input).map_err(error)?;
    if crate::player::is_link(&metadata) {
        return Err(invalid("不会跟随内容来源中的文件或目录链接。"));
    }
    let mut members = Members::new();
    let mut remaining = MAX_BYTES;
    let mut append = |path: &str, reader: &mut dyn Read, size: u64| -> Result<(), CommandError> {
        let relative = destination(path)?;
        if members.len() >= MAX_PATHS || members.contains_key(&relative) {
            return Err(invalid("内容超过 25,000 项，或多个条目映射到了同一路径。"));
        }
        remaining = remaining
            .checked_sub(size)
            .ok_or_else(|| invalid("本次附加内容超过 1 GiB。"))?;
        let material = consume(&relative, reader, size)?;
        members.insert(relative, material);
        Ok(())
    };
    let target = source.target.trim();
    if metadata.is_dir() || source.unpack_zip {
        let prefix = if target.is_empty() {
            String::new()
        } else {
            format!("{}/", destination(target)?)
        };
        if metadata.is_dir() {
            let mut to_visit = vec![input.clone()];
            let mut visited = 0;
            while let Some(dir) = to_visit.pop() {
                if dir != *input {
                    crate::player::checked_under(input, dir.strip_prefix(input).map_err(error)?)?;
                }
                #[cfg(windows)]
                let _hold = ylmcl_storage::pin_directory(&dir, false).map_err(error)?;
                for entry in fs::read_dir(&dir).map_err(error)? {
                    let entry = entry.map_err(error)?;
                    visited += 1;
                    if visited > MAX_PATHS * 2 {
                        return Err(invalid("来源目录过大。"));
                    }
                    let path = entry.path();
                    let kind = entry.metadata().map_err(error)?;
                    if crate::player::is_link(&kind) {
                        return Err(invalid("不会跟随内容来源中的文件或目录链接。"));
                    }
                    if kind.is_dir() {
                        to_visit.push(path);
                    } else if kind.is_file() {
                        let relative = path
                            .strip_prefix(input)
                            .map_err(error)?
                            .to_str()
                            .ok_or_else(|| invalid("来源路径不能表示为可移植文本。"))?
                            .replace('\\', "/");
                        let mut file = CheckedFile::open(&path).map_err(error)?;
                        append(&format!("{prefix}{relative}"), &mut file, kind.len())?;
                    } else {
                        return Err(invalid("来源包含不能复制的特殊文件。"));
                    }
                }
            }
        } else {
            let mut archive = PackArchive::open(input).map_err(error)?;
            let names: Vec<_> = archive
                .names()
                .filter(|n| !n.ends_with('/'))
                .take(MAX_PATHS + 1)
                .map(str::to_owned)
                .collect();
            if names.len() > MAX_PATHS || archive.has_duplicate_names() {
                return Err(invalid("ZIP 中有重名条目，或内容超过 25,000 项。"));
            }
            for name in names {
                let entry = ylmcl_core::SafeRelativePath::parse(&name).map_err(error)?;
                let key = format!("{prefix}{}", entry.as_str());
                archive
                    .visit_member(&name, |reader, size| {
                        append(&key, reader, size).map_err(|e| e.message)
                    })
                    .map_err(error)?;
            }
        }
    } else if metadata.is_file() {
        let name = if target.is_empty() {
            input
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| invalid("请填写目标文件名。"))?
        } else {
            target
        };
        append(
            name,
            &mut CheckedFile::open(input).map_err(error)?,
            metadata.len(),
        )?;
    } else {
        return Err(invalid("请选择普通文件、目录或 ZIP。"));
    }
    if members.is_empty() {
        return Err(invalid("来源没有可安装的文件。"));
    }
    super::portable_slots(members.keys())?;
    Ok(members)
}
