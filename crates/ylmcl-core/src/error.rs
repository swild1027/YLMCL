use std::fmt;

pub type PlanResult<T> = Result<T, PlanError>;

/// One error type for version resolution, install planning and launch planning.
///
/// The launcher and the installer used to carry separate error types: the
/// installer had this enum and the launcher had String. Keeping one enum means
/// shared code can propagate failures without converting through text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    UnknownVersion(String),
    InheritanceCycle(String),
    InheritanceTooDeep(String),
    MissingMainClass(String),
    MissingClientDownload(String),
    MissingChecksum {
        path: String,
    },
    InvalidChecksum {
        path: String,
        value: String,
    },
    UnsafePath {
        value: String,
        reason: String,
    },
    InvalidLibrary {
        name: String,
        reason: String,
    },
    InvalidVersion {
        id: String,
        reason: String,
    },
    LoaderConflict(String),
    ConflictingGc(String),
    InvalidIdentity {
        account_type: String,
        reason: String,
    },
    VersionNotFound(String),
    VersionJsonRead {
        path: String,
        reason: String,
    },
    VersionJsonParse {
        path: String,
        reason: String,
    },
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanError::UnknownVersion(id) => write!(f, "未知版本：{id}"),
            PlanError::InheritanceCycle(id) => write!(f, "版本继承出现循环：{id}"),
            PlanError::InheritanceTooDeep(id) => write!(f, "版本继承层级过深：{id}"),
            PlanError::MissingMainClass(id) => write!(f, "版本 JSON 缺少 mainClass：{id}"),
            PlanError::MissingClientDownload(id) => write!(f, "版本缺少客户端 jar 下载信息：{id}"),
            PlanError::MissingChecksum { path } => write!(f, "缺少 SHA1 校验值：{path}"),
            PlanError::InvalidChecksum { path, value } => {
                write!(f, "SHA1 格式不正确：{path} = {value}")
            }
            PlanError::UnsafePath { value, reason } => {
                write!(f, "不安全的相对路径：{value}（{reason}）")
            }
            PlanError::InvalidLibrary { name, reason } => {
                write!(f, "库文件无效：{name}（{reason}）")
            }
            PlanError::InvalidVersion { id, reason } => {
                write!(f, "版本 JSON 无效：{id}（{reason}）")
            }
            PlanError::LoaderConflict(message) => write!(f, "加载器识别冲突：{message}"),
            PlanError::ConflictingGc(id) => write!(
                f,
                "版本 {id} 同时启用了 UseZGC 与 UseG1GC，无法确定垃圾收集器"
            ),
            PlanError::InvalidIdentity {
                account_type,
                reason,
            } => {
                write!(f, "启动身份 {account_type:?} 无效：{reason}")
            }
            PlanError::VersionNotFound(folder) => write!(f, "找不到版本 JSON：{folder}"),
            PlanError::VersionJsonRead { path, reason } => {
                write!(f, "读取 {path} 失败：{reason}")
            }
            PlanError::VersionJsonParse { path, reason } => {
                write!(f, "解析 {path} 失败：{reason}")
            }
        }
    }
}

impl std::error::Error for PlanError {}
