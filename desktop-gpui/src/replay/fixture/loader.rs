//! An opt-in, loopback-only loader timing witness. The only executable input
//! is compiled below from this source using the developer's explicit JDK.
use super::*;
use std::{
    collections::HashMap, fs, os::windows::process::CommandExt, path::PathBuf, process::Command,
};
use ylmcl_storage::sha1_hex;

struct Material {
    bytes: Vec<u8>,
    delay: u64,
}
pub(super) struct Server {
    routes: HashMap<String, Material>,
    java: PathBuf,
}
fn run(bin: &Path, dir: &Path, tool: &str, args: &[&str]) -> io::Result<()> {
    let r = Command::new(bin.join(tool))
        .args(args)
        .current_dir(dir)
        .creation_flags(0x0800_0000)
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .output()?;
    if r.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("fixture {tool} failed")))
    }
}
impl Server {
    pub(super) fn new(data: &Path, url: &str) -> io::Result<Self> {
        let bin = PathBuf::from(
            std::env::var_os("YLMCL_COMPAT_JDK")
                .ok_or_else(|| io::Error::other("requires YLMCL_COMPAT_JDK"))?,
        )
        .join("bin");
        let here = data.join("installer-witness");
        fs::create_dir(&here)?;
        fs::write(
            here.join("LoaderDemo.java"),
            r#"public final class LoaderDemo {
            public static void main(String[] args) throws Exception {
                System.out.println("local test processor " + args[0]);
                Thread.sleep(285);
            }
        }"#,
        )?;
        run(
            &bin,
            &here,
            "javac.exe",
            &["-proc:none", "--release", "17", "LoaderDemo.java"],
        )?;
        run(
            &bin,
            &here,
            "jar.exe",
            &["cfe", "tool.jar", "LoaderDemo", "LoaderDemo.class"],
        )?;
        let mut routes = HashMap::new();
        let mut add = |route: &str, bytes: Vec<u8>, delay: u64| {
            let file =
                json!({"url":format!("{url}{route}"),"sha1":sha1_hex(&bytes),"size":bytes.len()});
            routes.insert(route.to_owned(), Material { bytes, delay });
            file
        };
        let client = add("/client", vec![0x2a; 512 * 1024], 450);
        let mut objects = serde_json::Map::new();
        for n in 0..256 {
            let data = format!("tree-{n}").repeat(512).into_bytes();
            let hash = sha1_hex(&data);
            let path = format!("/{}/{hash}", &hash[..2]);
            objects.insert(
                format!("forest/leaf-{n}"),
                json!({"hash":hash,"size":data.len()}),
            );
            add(&path, data, 35);
        }
        let mut index = add(
            "/index",
            json!({"objects":objects}).to_string().into_bytes(),
            250,
        );
        index["id"] = json!("5");
        for name in ["manifest", "1.20.1.json"] {
            let mut body = if name == "manifest" {
                json!({"latest":{"release":"1.20.1","snapshot":"1.20.1"},"versions":[{"id":"1.20.1","type":"release","releaseTime":"2023-06-12T00:00:00Z","time":"2023-06-12T00:00:00Z","url":format!("{url}/1.20.1.json")}]})
            } else {
                json!({"id":"1.20.1","type":"release","mainClass":"Inert","libraries":[],"downloads":{"client":client},"assetIndex":index,"javaVersion":{"majorVersion":17}})
            };
            if name != "manifest" {
                let mut libs = Vec::new();
                for i in 0..77 {
                    let mut artifact = add(
                        &format!("/runtime/{i}"),
                        format!("runtime-{i}").repeat(128).into_bytes(),
                        165,
                    );
                    artifact["path"] = json!(format!("sample/runtime{i}/1/runtime{i}-1.jar"));
                    libs.push(json!({"name":format!("sample:runtime{i}:1"),"downloads":{"artifact":artifact}}));
                }
                body["libraries"] = json!(libs);
            }
            add(&format!("/{name}"), body.to_string().into_bytes(), 100);
        }
        let mut tools = Vec::new();
        for i in 0..36 {
            let payload = if i == 0 {
                fs::read(here.join("tool.jar"))?
            } else {
                format!("helper-{i}").repeat(512).into_bytes()
            };
            let mut artifact = add(&format!("/tool/{i}"), payload, 110);
            artifact["path"] = json!(format!("sample/tool{i}/1/tool{i}-1.jar"));
            tools.push(
                json!({"name":format!("sample:tool{i}:1"),"downloads":{"artifact":artifact}}),
            );
        }
        let steps=(0..6).map(|i|json!({"jar":"sample:tool0:1","classpath":[],"args":[i.to_string()],"sides":["client"]})).collect::<Vec<_>>();
        let id = "1.20.1-forge-47.4.20";
        fs::write(
            here.join("version.json"),
            json!({"id":id,"inheritsFrom":"1.20.1","libraries":[]}).to_string(),
        )?;
        fs::write(here.join("install_profile.json"),json!({"spec":1,"version":id,"minecraft":"1.20.1","data":{},"processors":steps,"libraries":tools}).to_string())?;
        run(
            &bin,
            &here,
            "jar.exe",
            &["cf", "loader.jar", "install_profile.json", "version.json"],
        )?;
        let path = "/net/minecraftforge/forge/1.20.1-47.4.20/forge-1.20.1-47.4.20-installer.jar";
        let bytes = fs::read(here.join("loader.jar"))?;
        add(&format!("{path}.sha1"), sha1_hex(&bytes).into_bytes(), 40);
        add(path, bytes, 220);
        let known: HashMap<_, _> = routes
            .iter()
            .map(|(p, d)| (p, sha1_hex(&d.bytes)))
            .collect();
        fs::write(here.join("expected.json"), serde_json::to_vec(&known)?)?;
        Ok(Self {
            routes,
            java: bin.join("java.exe"),
        })
    }
    pub(super) fn java(&self) -> PathBuf {
        self.java.clone()
    }
    pub(super) async fn respond(&self, route: &str, stream: &mut TcpStream) -> io::Result<()> {
        let Some(file) = self.routes.get(route) else {
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await?;
            return stream.shutdown().await;
        };
        tokio::time::sleep(Duration::from_millis(file.delay)).await;
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            file.bytes.len()
        );
        stream.write_all(header.as_bytes()).await?;
        if route == "/client" {
            for chunk in file.bytes.chunks(64 * 1024) {
                stream.write_all(chunk).await?;
                tokio::time::sleep(Duration::from_millis(115)).await;
            }
        } else {
            stream.write_all(&file.bytes).await?;
        }
        stream.shutdown().await
    }
}
