//! Read-only Minecraft world observations. Transfers and instance ownership stay outside this module.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldPoint {
    pub dimension: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerContents {
    pub block_entity: String,
    pub items: BTreeMap<String, i64>,
}

#[cfg(feature = "world-read")]
pub mod probe {
    use super::*;
    use std::{
        fs,
        io::{Read, Seek, SeekFrom},
        path::{Path, PathBuf},
    };
    type Result<T> = std::result::Result<T, String>;
    fn error(e: impl std::fmt::Display) -> String {
        e.to_string()
    }
    fn invalid(e: impl Into<String>) -> String {
        e.into()
    }
    fn segment(v: &str) -> Result<&str> {
        let p = crate::SafeRelativePath::parse(v).map_err(error)?;
        if p.as_str().contains('/') {
            return Err("维度路径段无效。".into());
        }
        Ok(v)
    }
    fn checked_under(root: &Path, rel: &Path) -> Result<PathBuf> {
        let mut p = root.to_owned();
        for c in rel.components() {
            let std::path::Component::Normal(s) = c else {
                return Err("区域路径越界。".into());
            };
            p.push(s);
            let meta = fs::symlink_metadata(&p);
            match meta {
                Ok(m) => {
                    #[cfg(windows)]
                    let linked = {
                        use std::os::windows::fs::MetadataExt;
                        m.file_attributes() & 0x400 != 0
                    };
                    #[cfg(not(windows))]
                    let linked = m.file_type().is_symlink();
                    if linked {
                        return Err("区域路径包含链接。".into());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(p)
    }
    /// Only fields displayed by the player. Unknown or older tags are optional.
    #[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
    pub struct Level {
        #[serde(rename = "LevelName")]
        pub name: String,
        #[serde(rename = "DataVersion")]
        pub data_version: Option<i32>,
        #[serde(rename = "LastPlayed")]
        pub last_played: Option<i64>,
        #[serde(rename = "GameType")]
        pub mode: Option<i32>,
        #[serde(rename = "hardcore")]
        pub hardcore: Option<bool>,
        #[serde(rename = "Version")]
        pub version: Option<LevelVersion>,
    }
    #[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
    pub struct LevelVersion {
        #[serde(rename = "Name")]
        pub name: Option<String>,
    }
    pub fn level(world: &Path) -> Result<Level> {
        let path = checked_under(world, Path::new("level.dat"))?;
        let meta = fs::symlink_metadata(&path).map_err(error)?;
        if !meta.is_file() || meta.len() > 16 << 20 {
            return Err(invalid("level.dat 不是可读取的普通文件或过大"));
        }
        let file = fs::File::open(path).map_err(error)?;
        read_level(file)
    }
    pub fn read_level(file: impl Read) -> Result<Level> {
        #[derive(Deserialize)]
        struct Root {
            #[serde(rename = "Data")]
            data: Level,
        }
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(file)
            .take((32 << 20) + 1)
            .read_to_end(&mut raw)
            .map_err(error)?;
        if raw.len() > 32 << 20 {
            return Err(invalid("level.dat 解压后超过 32 MiB"));
        }
        let value: Root = fastnbt::from_bytes(&raw).map_err(error)?;
        Ok(value.data)
    }

    pub fn region(world: &Path, p: &WorldPoint) -> Result<(PathBuf, i32, i32)> {
        let rel = match p.dimension.as_str() {
            "minecraft:overworld" => PathBuf::new(),
            "minecraft:the_nether" => "DIM-1".into(),
            "minecraft:the_end" => "DIM1".into(),
            custom => {
                let (namespace, path) = custom
                    .split_once(':')
                    .ok_or_else(|| invalid("维度应为命名空间标识。"))?;
                let valid = |v: &str| {
                    !v.is_empty()
                        && v.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b)
                        })
                };
                if !valid(namespace) || !path.split('/').all(valid) {
                    return Err(invalid("无效的维度标识。"));
                }
                let mut rel = PathBuf::from("dimensions").join(segment(namespace)?);
                for part in path.split('/') {
                    rel.push(segment(part)?);
                }
                rel
            }
        };
        let cx = p.x.div_euclid(16);
        let cz = p.z.div_euclid(16);
        let file =
            rel.join("region")
                .join(format!("r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32)));
        Ok((checked_under(world, &file)?, cx, cz))
    }
    #[derive(Deserialize)]
    struct Chunk {
        #[serde(default)]
        block_entities: Option<Vec<Entity>>,
        #[serde(rename = "Level")]
        level: Option<Legacy>,
    }
    #[derive(Deserialize)]
    struct Legacy {
        #[serde(rename = "TileEntities")]
        entities: Option<Vec<Entity>>,
    }
    #[derive(Deserialize)]
    struct Entity {
        x: Option<i32>,
        y: Option<i32>,
        z: Option<i32>,
        id: Option<String>,
        #[serde(rename = "Items")]
        items: Option<Vec<Item>>,
        #[serde(rename = "LootTable")]
        loot: Option<String>,
    }
    #[derive(Deserialize)]
    struct Item {
        id: String,
        #[serde(alias = "Count")]
        count: i64,
    }
    pub fn container(world: &Path, p: &WorldPoint) -> Result<ContainerContents> {
        const LIMIT: u64 = 32 << 20;
        let (path, cx, cz) = region(world, p)?;
        let mut file = fs::File::open(&path).map_err(error)?;
        let offset = 4 * (cx.rem_euclid(32) + 32 * cz.rem_euclid(32));
        file.seek(SeekFrom::Start(offset as u64)).map_err(error)?;
        let mut loc = [0; 4];
        file.read_exact(&mut loc).map_err(error)?;
        let sector = u32::from_be_bytes([0, loc[0], loc[1], loc[2]]);
        if sector < 2 || loc[3] == 0 {
            return Err(invalid("该位置没有已写入的区块。"));
        }
        file.seek(SeekFrom::Start(u64::from(sector) * 4096))
            .map_err(error)?;
        let mut header = [0; 5];
        file.read_exact(&mut header).map_err(error)?;
        let n = u32::from_be_bytes(header[..4].try_into().unwrap());
        if n < 1 || n > u32::from(loc[3]) * 4096 - 4 {
            return Err(invalid("区块长度与扇区表不符。"));
        }
        let src: Box<dyn Read> = if header[4] & 128 != 0 {
            let rel = path
                .parent()
                .unwrap()
                .strip_prefix(world)
                .map_err(error)?
                .join(format!("c.{cx}.{cz}.mcc"));
            let ext = fs::File::open(checked_under(world, &rel)?).map_err(error)?;
            if ext.metadata().map_err(error)?.len() > LIMIT {
                return Err(invalid("外部区块过大。"));
            }
            Box::new(ext)
        } else {
            let mut buf = vec![0; (n - 1) as usize];
            file.read_exact(&mut buf).map_err(error)?;
            Box::new(std::io::Cursor::new(buf))
        };
        let decoder: Box<dyn Read> = match header[4] & 127 {
            1 => Box::new(flate2::read::GzDecoder::new(src)),
            2 => Box::new(flate2::read::ZlibDecoder::new(src)),
            3 => src,
            other => return Err(invalid(format!("暂不支持区块压缩类型 {other}。"))),
        };
        let mut bytes = Vec::new();
        decoder
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(error)?;
        if bytes.len() as u64 > LIMIT {
            return Err(invalid("区块解压数据过大。"));
        }
        let chunk: Chunk = fastnbt::from_bytes(&bytes).map_err(error)?;
        let entities = chunk
            .block_entities
            .or_else(|| chunk.level.and_then(|l| l.entities))
            .ok_or_else(|| invalid("无法识别区块的方块实体列表。"))?;
        let mut matching = entities
            .into_iter()
            .filter(|e| (e.x, e.y, e.z) == (Some(p.x), Some(p.y), Some(p.z)));
        let e = matching
            .next()
            .ok_or_else(|| invalid("该坐标没有可识别的容器方块实体。"))?;
        if matching.next().is_some() || e.loot.is_some() {
            return Err(invalid(
                "存在重复实体或尚未生成的战利品，不能断言物品数量。",
            ));
        }
        let mut value = ContainerContents {
            block_entity: e.id.ok_or_else(|| invalid("缺少实体类型。"))?,
            ..Default::default()
        };
        for item in e
            .items
            .ok_or_else(|| invalid("实体未提供可核验的 Items 清单。"))?
        {
            if item.count < 0 || item.id.is_empty() {
                return Err(invalid("物品计数或标识无效。"));
            }
            let n = value.items.entry(item.id).or_default();
            *n = n
                .checked_add(item.count)
                .ok_or_else(|| invalid("物品数量溢出。"))?;
        }
        Ok(value)
    }
}
