//! Resolve the equipped skin for a registered public game profile, never by display name.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

const IMAGE_LIMIT: usize = 4 * 1024 * 1024;
fn problem(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::NetworkFailed, message.into())
}
fn uuid_key(uuid: &str) -> Result<String, CommandError> {
    let id = uuid.replace('-', "").to_ascii_lowercase();
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CommandError::invalid_argument("游戏角色 UUID 无效"));
    }
    Ok(id)
}
fn texture(
    profile: &Value,
    uuid: &str,
    little: bool,
) -> Result<Option<(Url, SkinModel)>, CommandError> {
    if profile["id"]
        .as_str()
        .and_then(|s| uuid_key(s).ok())
        .as_deref()
        != Some(uuid)
    {
        return Err(problem("皮肤服务返回了其他游戏角色"));
    }
    let properties = profile["properties"]
        .as_array()
        .ok_or_else(|| problem("角色资料缺少属性列表"))?;
    let Some(p) = properties.iter().find(|p| p["name"] == "textures") else {
        return Ok(None);
    };
    let data = STANDARD
        .decode(p["value"].as_str().unwrap_or(""))
        .map_err(|_| problem("角色材质编码无效"))?;
    let doc: Value = serde_json::from_slice(&data).map_err(|_| problem("角色材质资料无效"))?;
    if let Some(id) = doc["profileId"].as_str() {
        if uuid_key(id)? != uuid {
            return Err(problem("材质与游戏角色不一致"));
        }
    }
    let skins = doc["textures"]
        .as_object()
        .ok_or_else(|| problem("缺少角色材质信息"))?;
    let Some(skin) = skins.get("SKIN") else {
        return Ok(None);
    };
    let mut url =
        Url::parse(skin["url"].as_str().unwrap_or("")).map_err(|_| problem("无效皮肤地址"))?;
    let trusted = if little {
        url.host_str() == Some("littleskin.cn") && url.path().starts_with("/textures/")
    } else {
        url.host_str() == Some("textures.minecraft.net") && url.path().starts_with("/texture/")
    };
    if !trusted
        || !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(problem("皮肤地址不属于此账号提供方"));
    }
    url.set_scheme("https")
        .map_err(|_| problem("皮肤地址不支持 HTTPS"))?;
    Ok(Some((
        url,
        if skin["metadata"]["model"] == "slim" {
            SkinModel::Slim
        } else {
            SkinModel::Classic
        },
    )))
}
async fn read(client: &Client, url: Url, limit: usize) -> Result<Vec<u8>, CommandError> {
    let mut res = client
        .get(url)
        .send()
        .await
        .map_err(|e| problem(format!("无法连接皮肤服务：{}", e.without_url())))?;
    if res.status() != reqwest::StatusCode::OK {
        return Err(problem(format!(
            "皮肤服务返回 HTTP {}",
            res.status().as_u16()
        )));
    }
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| problem("皮肤传输中断"))? {
        if data.len() + chunk.len() > limit {
            return Err(problem("角色材质超过大小限制"));
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}
async fn fetch(uuid: &str, little: bool) -> Result<Option<(Vec<u8>, SkinModel)>, CommandError> {
    let uuid = uuid_key(uuid)?;
    let root = if little {
        "https://littleskin.cn/api/yggdrasil/sessionserver"
    } else {
        "https://sessionserver.mojang.com"
    };
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| problem("无法初始化皮肤请求"))?;
    let url =
        Url::parse(&format!("{root}/session/minecraft/profile/{uuid}")).expect("validated UUID");
    let profile: Value = serde_json::from_slice(&read(&client, url, 128 * 1024).await?)
        .map_err(|_| problem("无法解析角色资料"))?;
    let Some((url, model)) = texture(&profile, &uuid, little)? else {
        return Ok(None);
    };
    let data = read(&client, url, IMAGE_LIMIT).await?;
    tokio::task::spawn_blocking(move || {
        let mut decoder = png::Decoder::new(data.as_slice());
        decoder.set_limits(png::Limits {
            bytes: 16 * 1024 * 1024,
        });
        let mut reader = decoder
            .read_info()
            .map_err(|_| problem("提供方返回的不是有效 PNG 皮肤"))?;
        let (w, h) = reader.info().size();
        if w < 64 || w > 1024 || w % 64 != 0 || (h != w && (h != w / 2 || model == SkinModel::Slim))
        {
            return Err(problem(format!("不支持的皮肤尺寸 {w}×{h}")));
        }
        reader
            .next_frame(&mut vec![0; reader.output_buffer_size()])
            .map_err(|_| problem("提供方皮肤 PNG 不完整"))?;
        Ok(Some((data, model)))
    })
    .await
    .map_err(|_| problem("皮肤解码没有完成"))?
}

#[derive(Serialize, Deserialize)]
struct EquippedCache {
    model: SkinModel,
    digest: Option<String>,
}

fn cache_path(data: &Path, id: &str, uuid: &str) -> Result<PathBuf, CommandError> {
    let provider = if id.starts_with(crate::littleskin::ACCOUNT_PREFIX) {
        "littleskin"
    } else {
        "microsoft"
    };
    Ok(data
        .join("cache/equipped-skins")
        .join(format!("{provider}-{}.json", uuid_key(uuid)?)))
}

fn read_cache(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, CommandError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(storage_error(path, "read skin cache", error)),
    };
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| storage_error(path, "read skin cache", error))?;
    Ok((bytes.len() as u64 <= limit).then_some(bytes))
}

impl AppService {
    /// Store a pointer to the already validated raster. Cache keys include
    /// the provider and the registered UUID, never a display name.
    pub fn remember_equipped_skin(
        &self,
        id: &str,
        model: SkinModel,
        digest: Option<String>,
    ) -> Result<(), CommandError> {
        let (_, uuid) = self.appearance_identity(&AppearanceTarget::Account(id.into()))?;
        let file = cache_path(self.require_data_dir()?, id, &uuid)?;
        let bytes = serde_json::to_vec(&EquippedCache { model, digest })
            .map_err(|error| storage_error(&file, "encode skin cache", error))?;
        write_atomic_blocking(&file, &bytes)
            .map_err(|error| storage_error(&file, "write skin cache", error))
    }

    pub fn cached_equipped_skin(
        &self,
        id: String,
    ) -> Result<Option<AppearanceSnapshot>, CommandError> {
        let target = AppearanceTarget::Account(id.clone());
        if !online_target(&target) {
            return Ok(None);
        }
        let (display_name, uuid) = self.appearance_identity(&target)?;
        let data = self.require_data_dir()?;
        let file = cache_path(data, &id, &uuid)?;
        let Some(entry) = read_cache(&file, 1024)?
            .and_then(|bytes| serde_json::from_slice::<EquippedCache>(&bytes).ok())
        else {
            return Ok(None);
        };
        let png = match entry.digest {
            Some(digest) if digest.len() == 40 && digest.bytes().all(|c| c.is_ascii_hexdigit()) => {
                let path = data.join("cache/rasters").join(&digest);
                let Some(bytes) = read_cache(&path, IMAGE_LIMIT as u64)?
                    .filter(|bytes| ylmcl_storage::sha1_hex(bytes) == digest)
                else {
                    return Ok(None);
                };
                Some(bytes)
            }
            Some(_) => return Ok(None),
            None => None,
        };
        Ok(Some(AppearanceSnapshot {
            target,
            display_name,
            model: entry.model,
            source: AppearanceSource::Account,
            default_uuid: png.is_none().then_some(uuid),
            png,
        }))
    }

    pub async fn equipped_account_skin(
        &self,
        id: String,
    ) -> Result<AppearanceSnapshot, CommandError> {
        let target = AppearanceTarget::Account(id.clone());
        if !super::online_target(&target) {
            return Err(CommandError::invalid_argument("离线身份不从网络同步皮肤"));
        }
        let (display_name, uuid) = self.appearance_identity(&target)?;
        let result = fetch(&uuid, id.starts_with(crate::littleskin::ACCOUNT_PREFIX)).await?;
        let default_uuid = result.is_none().then_some(uuid);
        let (png, model) = result.map_or((None, SkinModel::Classic), |(data, m)| (Some(data), m));
        Ok(AppearanceSnapshot {
            target,
            display_name,
            default_uuid,
            model,
            png,
            source: AppearanceSource::Account,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "123456781234123412341234567890ab";

    #[test]
    fn equipped_skin_cache_survives_restart_and_is_bound_to_provider_and_uuid() {
        let data = tempfile::tempdir().unwrap();
        let make = || {
            AppService::new(crate::AppConfig {
                data_dir: Some(data.path().to_owned()),
                ..Default::default()
            })
            .unwrap()
        };
        let accounts = crate::accounts::AccountsStore::new(&data.path().join("auth"));
        let microsoft = format!("msa-{ID}");
        let little = format!("littleskin-{ID}");
        for id in [&microsoft, &little] {
            accounts
                .upsert(&ylmcl_contract::AccountSummary {
                    account_id: id.clone(),
                    player_name: "SameName".into(),
                    player_uuid: ID.into(),
                    needs_reauth: false,
                })
                .unwrap();
        }
        let skin = include_bytes!("../../../../frontend/public/minecraft/steve.png");
        let service = make();
        let digest = service.appearance_image_key(skin).unwrap();
        service
            .remember_equipped_skin(&microsoft, SkinModel::Classic, Some(digest.clone()))
            .unwrap();
        let reopened = make();
        let hit = reopened
            .cached_equipped_skin(microsoft.clone())
            .unwrap()
            .unwrap();
        assert_eq!(hit.source, AppearanceSource::Account);
        assert_eq!(hit.png.as_deref(), Some(skin.as_slice()));
        assert!(reopened
            .cached_equipped_skin(little.clone())
            .unwrap()
            .is_none());
        reopened
            .remember_equipped_skin(&little, SkinModel::Classic, None)
            .unwrap();
        assert_eq!(
            reopened
                .cached_equipped_skin(little)
                .unwrap()
                .unwrap()
                .default_uuid
                .as_deref(),
            Some(ID)
        );
        fs::write(data.path().join("cache/rasters").join(digest), b"corrupt").unwrap();
        assert!(reopened.cached_equipped_skin(microsoft).unwrap().is_none());
    }

    fn profile(id: &str, skin: Value) -> Value {
        let bytes = serde_json::to_vec(&json!({"profileId":id,"textures":skin})).unwrap();
        json!({"id":ID,"properties":[{"name":"textures","value":STANDARD.encode(bytes)}]})
    }
    #[test]
    fn identity_and_provider_bound_materials_not_names_or_arbitrary_urls() {
        let s = json!({"SKIN":{"url":"http://textures.minecraft.net/texture/abc","metadata":{"model":"slim"}}});
        let (url, model) = texture(&profile(ID, s.clone()), ID, false)
            .unwrap()
            .unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(model, SkinModel::Slim);
        assert!(texture(&profile(ID, s.clone()), ID, true).is_err());
        assert!(texture(&profile("223456781234123412341234567890ab", s), ID, false).is_err());
        assert!(texture(
            &profile(
                ID,
                json!({"SKIN":{"url":"https://other.example/textures/a"}})
            ),
            ID,
            true
        )
        .is_err());
        assert!(texture(&profile(ID, json!({})), ID, false)
            .unwrap()
            .is_none());
        assert!(texture(
            &profile(
                ID,
                json!({"SKIN":{"url":"https://littleskin.cn/textures/h"}})
            ),
            ID,
            true
        )
        .unwrap()
        .is_some());
    }

    #[tokio::test]
    #[ignore = "reads public Mojang and LittleSkin game profiles; no account credentials"]
    async fn public_equipped_texture_on_both_services() {
        let data = tempfile::tempdir().unwrap();
        let service = AppService::new(crate::AppConfig {
            data_dir: Some(data.path().to_owned()),
            ..Default::default()
        })
        .unwrap();
        let accounts = crate::accounts::AccountsStore::new(&data.path().join("auth"));
        for (name, id, little) in [
            ("Mojang", "069a79f444e94726a5befca90e38aaf5", false),
            ("LittleSkin", "2e0d7de0e85c41bf84c6551611346788", true),
        ] {
            let account_id = format!("{}-{id}", if little { "littleskin" } else { "msa" });
            accounts
                .upsert(&ylmcl_contract::AccountSummary {
                    account_id: account_id.clone(),
                    player_name: "SameName".into(),
                    player_uuid: id.to_owned(),
                    needs_reauth: false,
                })
                .unwrap();
            let snapshot = service.equipped_account_skin(account_id).await.unwrap();
            assert_eq!(snapshot.source, AppearanceSource::Account);
            let model = snapshot.model;
            let png = snapshot.png.expect("public sample has a skin");
            let digest = ylmcl_storage::sha1_hex(&png);
            println!("{name} {model:?} {} bytes {digest}", png.len());
            if let Some(dir) = std::env::var_os("YLMCL_SKIN_TEST_EVIDENCE") {
                std::fs::write(Path::new(&dir).join(format!("{name}.png")), png).unwrap();
            }
        }
    }
}
