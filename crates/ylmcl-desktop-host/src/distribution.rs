//! Fixed two-component release channel. Notices never enter this module.
mod activation;
#[cfg(test)]
mod tests;
use crate::suite_install;
pub use activation::{recover_entry, start, status, Startup};
use ring::signature::{UnparsedPublicKey, ED25519};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use ylmcl_app::AppService;
use ylmcl_storage::{copy_hash::sha256_file, write_json_atomic_blocking, FileLease};

const INDEX: &str =
    "https://github.com/swild1027/YLMCL/releases/latest/download/ylmcl-release.json";
const LAUNCHER: &str = "ylmcl-gpui.exe";
const SUPERVISOR: &str = "ylmcl-session-supervisor.exe";
const BUSY: &str = "有游戏、工作台或安装任务正在运行，请稍后再试。";
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn directory(data: &Path) -> PathBuf {
    data.join("native-desktop/releases")
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn lock(data: &Path) -> Result<FileLease> {
    FileLease::try_acquire(&directory(data).join("change.lease"), false)
        .map_err(err)?
        .ok_or(BUSY.into())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    version: Version,
    url: String,
    sha256: String,
    size: u64,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    schema: u32,
    product: Version,
    platform: String,
    expires: u64,
    notes: String,
    #[serde(default)]
    feedback: Option<String>,
    launcher: Asset,
    suite: Asset,
    protocol: u32,
    min_launcher: Version,
    min_suite: Version,
    launcher_sha256: String,
    supervisor_sha256: String,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Launcher,
    Suite,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
struct Plan {
    launcher: bool,
    suite: bool,
    previous_suite: Option<String>,
}
#[derive(Clone)]
pub struct Offer {
    signed: Envelope,
    release: Release,
    plan: Plan,
}
impl Offer {
    pub fn available(&self) -> bool {
        self.plan.launcher || self.plan.suite
    }
    pub fn launcher(&self) -> bool {
        self.plan.launcher
    }
    pub fn suite(&self) -> bool {
        self.plan.suite
    }
    pub fn description(&self) -> String {
        let r = &self.release;
        let mut parts = Vec::new();
        if self.launcher() {
            parts.push(format!("启动器 {}（含会话监控器）", r.launcher.version))
        }
        if self.suite() {
            parts.push(format!("服主套件 {}", r.suite.version))
        }
        if parts.is_empty() {
            parts.push("当前组件已是最新版".to_owned())
        }
        format!("YLMCL {} · {}\n{}", r.product, parts.join(" + "), r.notes)
    }
    fn assets(&self) -> impl Iterator<Item = &Asset> {
        self.launcher()
            .then_some(&self.release.launcher)
            .into_iter()
            .chain(self.suite().then_some(&self.release.suite))
    }
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn github_asset(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    let Some(path) = url
        .path()
        .strip_prefix("/swild1027/YLMCL/releases/download/")
    else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && path.split('/').count() == 2
        && path.split('/').all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"+-._".contains(&c))
        })
        && path.ends_with(".zip")
}
// The isolated QA build redirects transport only. The signed GitHub addresses
// and both Ed25519 checks are identical to the release path.
fn transport(url: &str) -> String {
    #[cfg(debug_assertions)]
    if let Some(port) = option_env!("YLMCL_QA_RELEASE_PORT").and_then(|s| s.parse::<u16>().ok()) {
        return format!(
            "http://127.0.0.1:{port}/{}",
            url.rsplit('/').next().unwrap()
        );
    }
    url.to_owned()
}
fn public_key() -> Result<Vec<u8>> {
    hex::decode(option_env!("YLMCL_RELEASE_PUBLIC_KEY").ok_or("此构建未配置官方发行公钥。")?)
        .map_err(err)
}
pub fn configured() -> bool {
    public_key().is_ok_and(|k| k.len() == 32)
}
impl Envelope {
    fn verify(&self, key: &[u8], fresh: bool) -> Result<Release> {
        UnparsedPublicKey::new(&ED25519, key)
            .verify(
                self.payload.as_bytes(),
                &hex::decode(&self.signature).map_err(err)?,
            )
            .map_err(|_| "发行清单签名不符")?;
        let r: Release = serde_json::from_str(&self.payload).map_err(err)?;
        if r.schema != 1
            || r.platform != "windows-x64"
            || r.protocol != 1
            || r.notes.chars().count() > 2000
            || r.min_launcher > r.launcher.version
            || r.min_suite > r.suite.version
            || !digest(&r.launcher_sha256)
            || !digest(&r.supervisor_sha256)
            || [&r.launcher, &r.suite].iter().any(|a| {
                !github_asset(&a.url)
                    || !digest(&a.sha256)
                    || !(1..=300 * 1024 * 1024).contains(&a.size)
            })
        {
            return Err("发行清单的目标、协议、版本或文件不受支持。".into());
        }
        if fresh && r.expires <= now() {
            return Err("发行清单已过期，请重新检查。".into());
        }
        Ok(r)
    }
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let f = fs::File::open(path).map_err(err)?;
    if f.metadata().map_err(err)?.len() > 512 * 1024 {
        return Err("发行记录过大".into());
    }
    serde_json::from_reader(f).map_err(err)
}
fn remember(data: &Path, signed: &Envelope, release: &Release) -> Result<()> {
    let path = directory(data).join("latest.json");
    if path.try_exists().map_err(err)? {
        let known: Envelope = read(&path)?;
        let prior = known.verify(&public_key()?, false)?;
        if prior.product > release.product
            || (prior.product == release.product && known.payload != signed.payload)
            || prior.launcher.version > release.launcher.version
            || prior.suite.version > release.suite.version
            || [
                (prior.launcher.clone(), &release.launcher),
                (prior.suite.clone(), &release.suite),
            ]
            .iter()
            .any(|(a, b)| a.version == b.version && a.sha256 != b.sha256)
        {
            return Err("拒绝回退发行版本或替换同版本制品。".into());
        }
        if known.signature == signed.signature {
            return Ok(());
        }
    }
    write_json_atomic_blocking(path, signed).map_err(err)
}
/// Only a current, publisher-signed manifest may select the feedback service.
pub fn feedback_endpoint(data: &Path) -> Option<String> {
    let signed: Envelope = read(&directory(data).join("latest.json")).ok()?;
    let endpoint = signed.verify(&public_key().ok()?, true).ok()?.feedback?;
    let url = url::Url::parse(&endpoint).ok()?;
    (url.scheme() == "https"
        && url.domain().is_some()
        && url.port().is_none()
        && url.password().is_none()
        && url.username().is_empty()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path().ends_with("/v1")
        && url.as_str() == endpoint)
        .then_some(endpoint)
}

fn installed(data: &Path) -> Result<Option<(String, Version)>> {
    suite_install::identity(data)?
        .map(|(id, v)| Ok((id, Version::parse(&v).map_err(err)?)))
        .transpose()
}
fn plan(
    release: &Release,
    current: &Version,
    suite: Option<(String, Version)>,
    target: Target,
) -> Result<Plan> {
    let mut launcher = target == Target::Launcher && &release.launcher.version > current;
    let mut update = target == Target::Suite
        && suite
            .as_ref()
            .is_none_or(|(_, v)| v < &release.suite.version);
    if update && current < &release.min_launcher {
        launcher = true
    }
    if launcher && suite.as_ref().is_some_and(|(_, v)| v < &release.min_suite) {
        update = true
    }
    if (launcher && current >= &release.launcher.version)
        || (update
            && suite
                .as_ref()
                .is_some_and(|(_, v)| v >= &release.suite.version))
    {
        return Err("当前组件超出本次发行的兼容范围。".into());
    }
    Ok(Plan {
        launcher,
        suite: update,
        previous_suite: suite.map(|s| s.0),
    })
}
pub async fn check(
    service: &AppService,
    data: &Path,
    current: &str,
    target: Target,
) -> Result<Offer> {
    let key = public_key()?;
    let bytes = service.distribution_document(&transport(INDEX)).await?;
    let signed: Envelope = serde_json::from_slice(&bytes).map_err(err)?;
    let release = signed.verify(&key, true)?;
    let _lease = lock(data)?;
    remember(data, &signed, &release)?;
    let plan = plan(
        &release,
        &Version::parse(current).map_err(err)?,
        installed(data)?,
        target,
    )?;
    Ok(Offer {
        signed,
        release,
        plan,
    })
}
/// Link the signed ZIP digest to the identity used by the suite pointer.
/// This is also the recovery witness if the process dies between publications.
pub(crate) struct SuiteProof {
    pub(crate) version: String,
    pub(crate) minimum: Version,
    pub(crate) id: String,
    signed: Envelope,
}
impl SuiteProof {
    fn from_package(data: &Path, r: &Release, signed: &Envelope) -> Result<Self> {
        use sha2::{Digest, Sha256};
        r.suite.verify(data)?;
        let file = fs::File::open(r.suite.file(data)).map_err(err)?;
        let mut zip = zip::ZipArchive::new(file).map_err(err)?;
        let mut bytes = Vec::new();
        zip.by_name("release.json")
            .map_err(err)?
            .take(16385)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        if bytes.len() > 16384 {
            return Err("套件清单过大".into());
        }
        Ok(Self {
            version: r.suite.version.to_string(),
            minimum: r.min_launcher.clone(),
            id: hex::encode(Sha256::digest(bytes)),
            signed: signed.clone(),
        })
    }
    pub(crate) fn persist(&self, dir: &Path) -> Result<()> {
        write_json_atomic_blocking(dir.join("origin.json"), &self.signed).map_err(err)
    }
}
pub(crate) fn legacy_minimum(data: &Path, dir: &Path) -> Result<Option<Version>> {
    let path = dir.join("origin.json");
    // A local protocol-1 package predating the floor has no external contract.
    if !path.try_exists().map_err(err)? {
        return Ok(None);
    }
    let signed: Envelope =
        read(&path).map_err(|_| "旧套件的发行记录无法读取，请重新核对签名包。")?;
    let r = signed.verify(&public_key()?, false)?;
    let proof = SuiteProof::from_package(data, &r, &signed)?;
    if dir.file_name().and_then(|n| n.to_str()) != Some(&proof.id) {
        return Err("套件来源记录与当前签名身份不一致，服主管理暂不可用。".into());
    }
    Ok(Some(proof.minimum))
}
impl Asset {
    fn file(&self, data: &Path) -> PathBuf {
        directory(data).join(format!("{}.zip", self.sha256))
    }
    fn verify(&self, data: &Path) -> Result<()> {
        let file = self.file(data);
        if fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && m.len() == self.size)
            && sha256_file(&file).map_err(err)? == self.sha256
        {
            Ok(())
        } else {
            Err("发行文件校验失败，请重新下载。".into())
        }
    }
}
pub async fn download(service: &AppService, data: &Path, offer: &Offer) -> Result<()> {
    let _lease = lock(data)?;
    offer.signed.verify(&public_key()?, true)?;
    remember(data, &offer.signed, &offer.release)?;
    for a in offer.assets() {
        if a.verify(data).is_ok() {
            continue;
        }
        service
            .distribution_file(&transport(&a.url), &a.sha256, a.size, &a.file(data))
            .await?;
        a.verify(data)?;
    }
    Ok(())
}
pub fn confirm(service: &AppService, data: &Path, offer: &Offer) -> Result<String> {
    let _lease = lock(data)?;
    if !offer.available() {
        return Err("没有需要安装的版本。".into());
    }
    let r = offer.signed.verify(&public_key()?, true)?;
    remember(data, &offer.signed, &r)?;
    if service.background_work_is_running() || !service.active_downloads().tasks.is_empty() {
        return Err(BUSY.into());
    }
    if installed(data)?.map(|v| v.0) != offer.plan.previous_suite {
        return Err("本地套件已变化，请重新检查。".into());
    }
    if offer.launcher() {
        for a in offer.assets() {
            a.verify(data)?
        }
    }
    let pending = directory(data).join("pending.json");
    if pending.try_exists().map_err(err)? {
        return Err("已有确认的更新等待下次启动。".into());
    }
    if offer.launcher() {
        r.extract(data)?;
        write_json_atomic_blocking(
            pending,
            &activation::Pending {
                signed: offer.signed.clone(),
                plan: offer.plan.clone(),
            },
        )
        .map_err(err)?;
        Ok("已确认。下次正常打开工作台时切换，游戏运行期间会延后。".into())
    } else {
        suite_install::install_release(
            data,
            &r.suite.file(data),
            &SuiteProof::from_package(data, &r, &offer.signed)?,
            offer.plan.previous_suite.as_deref(),
        )?;
        Ok(format!("服主套件 {} 已安装。", r.suite.version))
    }
}
impl Release {
    fn slot(&self, data: &Path) -> PathBuf {
        directory(data).join(&self.launcher.sha256)
    }
    fn pair(&self) -> [(&'static str, &str); 2] {
        [
            (LAUNCHER, &self.launcher_sha256),
            (SUPERVISOR, &self.supervisor_sha256),
        ]
    }
    fn verify_pair(&self, dir: &Path) -> Result<()> {
        if !fs::symlink_metadata(dir).map_err(err)?.is_dir()
            || fs::read_dir(dir).map_err(err)?.count() != 2
        {
            return Err("启动器目录异常".into());
        }
        for (name, hash) in self.pair() {
            let p = dir.join(name);
            if !fs::symlink_metadata(&p).map_err(err)?.is_file()
                || sha256_file(&p).map_err(err)? != hash
            {
                return Err(format!("{name} 校验失败"));
            }
        }
        Ok(())
    }
    fn extract(&self, data: &Path) -> Result<()> {
        let slot = self.slot(data);
        if slot.try_exists().map_err(err)? {
            return self.verify_pair(&slot);
        }
        let tmp = tempfile::tempdir_in(directory(data)).map_err(err)?;
        let mut zip = zip::ZipArchive::new(fs::File::open(self.launcher.file(data)).map_err(err)?)
            .map_err(err)?;
        if zip.len() != 2 {
            return Err("启动器与监控器必须成对交付。".into());
        }
        for (name, _) in self.pair() {
            let member = zip.by_name(name).map_err(err)?;
            let mut out = fs::File::create_new(tmp.path().join(name)).map_err(err)?;
            const MAX: u64 = 300 * 1024 * 1024;
            if io::copy(&mut member.take(MAX + 1), &mut out).map_err(err)? > MAX {
                return Err("启动器文件过大".into());
            }
            out.sync_all().map_err(err)?;
        }
        self.verify_pair(tmp.path())?;
        fs::rename(tmp.path(), slot).map_err(err)
    }
}
