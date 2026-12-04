//! Java-specific source selection. The transfer engine still owns retries,
//! resumable bytes, cache leases and SHA-256 verification.
use super::*;
use futures_util::future::join_all;
use reqwest::Url;
use serde::Deserialize;
use std::time::{Duration, Instant};
use ylmcl_download::{CancelToken, DownloadManager};

const TEMURIN_API: &str = "https://api.adoptium.net";
const TUNA: &str = "https://mirrors.tuna.tsinghua.edu.cn";
const NYIST: &str = "https://mirror.nyist.edu.cn";
const USTC: &str = "https://mirrors.ustc.edu.cn";
const ZULU_API: &str = "https://api.azul.com/metadata/v1/zulu/packages";
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const CATALOG_TIMEOUT: Duration = Duration::from_secs(6);

pub(super) struct Route {
    pub release: JavaRelease,
    pub sources: Vec<String>,
    estimate: f64,
}

fn kind_name(kind: JavaImageType) -> &'static str {
    match kind {
        JavaImageType::Jre => "jre",
        JavaImageType::Jdk => "jdk",
    }
}

fn temurin_mirrors(release: &JavaRelease) -> Option<[String; 3]> {
    let official = Url::parse(&release.url).ok()?;
    if release.release_channel != "release"
        || official.host_str() != Some("github.com")
        || official.scheme() != "https"
        || official.port().is_some()
        || official.query().is_some()
    {
        return None;
    }
    let parts: Vec<_> = official.path_segments()?.collect();
    let ["adoptium", repo, "releases", "download", tag, filename] = parts.as_slice() else {
        return None;
    };
    let major = release.major;
    let kind = kind_name(release.image_type);
    let safe_segment = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-' | b'+'))
    };
    if *repo != format!("temurin{major}-binaries")
        || !filename.starts_with(&format!("OpenJDK{major}U-{kind}_x64_windows_hotspot_"))
        || !filename.ends_with(".zip")
        || !safe_segment(filename)
        || !tag.starts_with("jdk")
        || !safe_segment(&tag.replace("%2B", "+").replace("%2b", "+"))
    {
        return None;
    }
    Some([
        format!("{TUNA}/Adoptium/{major}/{kind}/x64/windows/{filename}"),
        format!("{USTC}/adoptium/releases/{repo}/{tag}/{filename}"),
        format!("{NYIST}/Adoptium/{major}/{kind}/x64/windows/{filename}"),
    ])
}

async fn sample(
    manager: &DownloadManager,
    token: &CancelToken,
    url: String,
) -> Option<(String, u64, f64)> {
    let start = Instant::now();
    let (size, sampled) = tokio::time::timeout(PROBE_TIMEOUT, manager.sample_zip(&url, token))
        .await
        .ok()?
        .ok()?;
    let estimate = start.elapsed().as_secs_f64() * size as f64 / sampled as f64;
    Some((url, size, estimate))
}

async fn rank(
    manager: &DownloadManager,
    token: &CancelToken,
    release: JavaRelease,
    mirrors: Vec<String>,
    size_tolerance: u64,
) -> Option<Route> {
    let mut ranked = join_all(
        std::iter::once(release.url.clone())
            .chain(mirrors)
            .map(|url| sample(manager, token, url)),
    )
    .await
    .into_iter()
    .flatten()
    .filter(|(_, size, _)| release.size.abs_diff(*size) <= size_tolerance)
    .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.2.total_cmp(&b.2));
    // Azul metadata may round sizes; use the byte-exact HTTP size of a
    // responsive candidate, retaining the SHA-256 from official metadata.
    let mut release = release;
    let estimate = if let Some((_, size, estimate)) = ranked.first() {
        release.size = *size;
        *estimate
    } else if size_tolerance == 0 {
        f64::INFINITY
    } else {
        return None;
    };
    let mut sources: Vec<_> = ranked
        .into_iter()
        .filter(|(_, size, _)| *size == release.size)
        .map(|(url, _, _)| url)
        .collect();
    if !sources.contains(&release.url) {
        sources.push(release.url.clone());
    }
    Some(Route {
        release,
        sources,
        estimate,
    })
}

pub(super) async fn temurin_route(
    manager: &DownloadManager,
    token: &CancelToken,
    release: JavaRelease,
) -> Route {
    if let Some(mirrors) = temurin_mirrors(&release) {
        rank(manager, token, release, Vec::from(mirrors), 0)
            .await
            .unwrap()
    } else {
        Route {
            sources: vec![release.url.clone()],
            release,
            estimate: f64::INFINITY,
        }
    }
}

#[derive(Deserialize)]
struct ZuluEntry {
    package_uuid: String,
}

#[derive(Deserialize)]
struct ZuluMetadata {
    os: String,
    arch: String,
    hw_bitness: u16,
    java_version: Vec<i32>,
    openjdk_build_number: u32,
    java_package_type: JavaImageType,
    archive_type: String,
    availability_type: String,
    release_status: String,
    javafx_bundled: bool,
    sha256_hash: String,
    download_url: String,
    last_modified: Option<String>,
    size: u64,
}

impl ZuluMetadata {
    fn into_release(self, request: &JavaCatalogRequest) -> Option<JavaRelease> {
        let url = Url::parse(&self.download_url).ok()?;
        if self.java_version.first() != Some(&request.major)
            || self.java_package_type != request.image_type
            || self.hw_bitness != 64
            || self.os != "windows"
            || self.arch != "x86"
            || self.archive_type != "zip"
            || self.availability_type != "CA"
            || self.release_status != "ga"
            || self.javafx_bundled
            || !(64 * 1024..=1024 * 1024 * 1024).contains(&self.size)
            || self.sha256_hash.len() != 64
            || !self.sha256_hash.bytes().all(|c| c.is_ascii_hexdigit())
            || url.scheme() != "https"
            || url.host_str() != Some("cdn.azul.com")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.path().starts_with("/zulu/bin/")
            || !url.path().ends_with("-win_x64.zip")
        {
            return None;
        }
        let version = self
            .java_version
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(".");
        let sha256 = self.sha256_hash.to_ascii_lowercase();
        Some(JavaRelease {
            id: sha256.clone(),
            sha256,
            version: format!("{version}+{}", self.openjdk_build_number),
            major: request.major,
            architecture: "x64".into(),
            os: self.os,
            image_type: self.java_package_type,
            release_channel: "release".into(),
            published_at: self.last_modified,
            size: self.size,
            url: self.download_url,
        })
    }
}

async fn zulu_release(
    manager: &DownloadManager,
    token: &CancelToken,
    request: &JavaCatalogRequest,
) -> Option<JavaRelease> {
    let url = format!("{ZULU_API}/?java_version={}&os=windows&arch=x86_64&java_package_type={}&archive_type=zip&javafx_bundled=false&release_status=ga&availability_types=CA&latest=true&page_size=1", request.major, kind_name(request.image_type));
    let body = manager.fetch_bytes(&url, 16 * 1024, token).await.ok()?;
    let entry = serde_json::from_slice::<Vec<ZuluEntry>>(&body)
        .ok()?
        .into_iter()
        .next()?;
    if entry.package_uuid.len() != 36
        || !entry.package_uuid.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    let body = manager
        .fetch_bytes(
            &format!("{ZULU_API}/{}", entry.package_uuid),
            32 * 1024,
            token,
        )
        .await
        .ok()?;
    serde_json::from_slice::<ZuluMetadata>(&body)
        .ok()?
        .into_release(request)
}

impl AppService {
    pub(crate) async fn install_auto_java_task(
        &self,
        job: &Arc<Job>,
        major: i32,
    ) -> Result<JavaRuntime, CommandError> {
        validate_major(major)?;
        let data = self.require_data_dir()?;
        let manager = self.file_downloader(None)?;
        let mut last_error = None;
        // Keep custom/test catalogs isolated. On Windows x64 the default catalog
        // may compete with independently verified vendor packages.
        let multi_vendor = cfg!(all(windows, target_arch = "x86_64"))
            && self.config.java_api_url.trim_end_matches('/') == TEMURIN_API;
        for image_type in [JavaImageType::Jre, JavaImageType::Jdk] {
            let request = JavaCatalogRequest {
                major,
                image_type,
                early_access: false,
            };
            let temurin = self.java_catalog_for(request.clone(), &job.cancel);
            let (temurin, zulu) = if multi_vendor {
                tokio::join!(
                    tokio::time::timeout(CATALOG_TIMEOUT, temurin),
                    tokio::time::timeout(
                        CATALOG_TIMEOUT,
                        zulu_release(&manager, &job.cancel, &request)
                    )
                )
            } else {
                (Ok(temurin.await), Ok(None))
            };
            job.checkpoint().await?;
            let mut lost_temurin = false;
            let temurin = match temurin {
                Ok(Ok(releases)) => releases.into_iter().next(),
                Ok(Err(err)) => {
                    last_error = Some(err);
                    None
                }
                Err(_) => {
                    lost_temurin = true;
                    None
                }
            };
            let (temurin, zulu) = tokio::join!(
                async {
                    if let Some(release) = temurin {
                        Some(temurin_route(&manager, &job.cancel, release).await)
                    } else {
                        None
                    }
                },
                async {
                    let release = zulu.ok().flatten()?;
                    let static_url = release.url.replacen(
                        "https://cdn.azul.com/",
                        "https://static.azul.com/",
                        1,
                    );
                    rank(&manager, &job.cancel, release, vec![static_url], 100).await
                },
            );
            let mut routes: Vec<_> = [temurin, zulu].into_iter().flatten().collect();
            routes.sort_by(|a, b| a.estimate.total_cmp(&b.estimate));
            for route in routes {
                job.checkpoint().await?;
                match self
                    .acquire_java(job, route.release, Some(route.sources), data)
                    .await
                {
                    Err(err) if err.code == ErrorCode::NetworkFailed => last_error = Some(err),
                    outcome => return outcome,
                }
            }
            // A slow catalog is not proof that the old route is unavailable.
            // If no alternative worked, give it its normal request budget.
            if lost_temurin {
                if let Some(release) = self
                    .java_catalog_for(request, &job.cancel)
                    .await?
                    .into_iter()
                    .next()
                {
                    let route = temurin_route(&manager, &job.cancel, release).await;
                    return self
                        .acquire_java(job, route.release, Some(route.sources), data)
                        .await;
                }
            }
            if let Some(error) = last_error.take() {
                return Err(error);
            }
        }
        Err(CommandError::new(
            ErrorCode::JavaNotFound,
            format!("当前来源没有 Windows x64 Java {major} 正式版，请添加本机 Java。"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn temurin() -> JavaRelease {
        JavaRelease {
            id: "a".repeat(64), sha256: "a".repeat(64), major: 8, version: "8u514".into(),
            image_type: JavaImageType::Jre, architecture: "x64".into(), os: "windows".into(),
            release_channel: "release".into(), published_at: None, size: 40_149_424,
            url: "https://github.com/adoptium/temurin8-binaries/releases/download/jdk8u514-b01/OpenJDK8U-jre_x64_windows_hotspot_8u514b01.zip".into(),
        }
    }

    #[test]
    fn only_exact_official_temurin_archive_gets_mirror_routes() {
        let mut release = temurin();
        assert_eq!(
            temurin_mirrors(&release).unwrap(),
            [
                format!("{TUNA}/Adoptium/8/jre/x64/windows/OpenJDK8U-jre_x64_windows_hotspot_8u514b01.zip"),
                format!("{USTC}/adoptium/releases/temurin8-binaries/jdk8u514-b01/OpenJDK8U-jre_x64_windows_hotspot_8u514b01.zip"),
                format!("{NYIST}/Adoptium/8/jre/x64/windows/OpenJDK8U-jre_x64_windows_hotspot_8u514b01.zip"),
            ]
        );
        release.major = 17;
        assert!(temurin_mirrors(&release).is_none());
        let mut release = temurin();
        release.release_channel = "beta".into();
        assert!(temurin_mirrors(&release).is_none());
        release.release_channel = "release".into();
        release.url = release
            .url
            .replace("github.com/adoptium/", "github.com/other/");
        assert!(temurin_mirrors(&release).is_none());
    }

    async fn respond(
        size: u64,
        pause: Duration,
        is_zip: bool,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut io, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(io.read_u8().await.unwrap());
            }
            assert!(String::from_utf8(request)
                .unwrap()
                .to_ascii_lowercase()
                .contains("range: bytes=0-65535"));
            tokio::time::sleep(pause).await;
            let mut body = vec![0; 65_536];
            if is_zip {
                body[..4].copy_from_slice(b"PK\x03\x04");
            }
            io.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: 65536\r\nContent-Range: bytes 0-65535/{size}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
            io.write_all(&body).await.unwrap();
        });
        (format!("http://{addr}/java.zip"), task)
    }

    #[tokio::test]
    async fn ranks_real_zip_body_speed_and_keeps_only_matching_mirrors() {
        let mut release = temurin();
        let (origin, a) = respond(release.size, Duration::from_millis(300), true).await;
        let (faster, b) = respond(release.size, Duration::ZERO, true).await;
        let (wrong_size, c) = respond(release.size + 1, Duration::ZERO, true).await;
        let (not_zip, d) = respond(release.size, Duration::ZERO, false).await;
        release.url = origin.clone();
        let manager = DownloadManager::new(Default::default()).unwrap();
        let route = rank(
            &manager,
            &CancelToken::default(),
            release,
            vec![wrong_size, faster.clone(), not_zip],
            0,
        )
        .await
        .unwrap();
        assert_eq!(route.sources, [faster, origin]);
        for task in [a, b, c, d] {
            task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn accepts_rounded_zulu_size_without_changing_artifact_identity() {
        let mut release = temurin();
        let original_sha256 = release.sha256.clone();
        let exact_size = release.size - 47;
        let (url, served) = respond(exact_size, Duration::ZERO, true).await;
        release.url = url;
        let manager = DownloadManager::new(Default::default()).unwrap();
        let route = rank(&manager, &CancelToken::default(), release, vec![], 100)
            .await
            .unwrap();
        assert_eq!(route.release.size, exact_size);
        assert_eq!(route.release.sha256, original_sha256);
        served.await.unwrap();
    }
}
