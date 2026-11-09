//! Forge/NeoForge installer profiles: pure parsing and client-side step plans.
//!
//! A real installer jar contains `install_profile.json` plus the tool data it
//! extracts. This module only reads the profile and decides which processor
//! steps belong to the requested side; it does not run a process, download a
//! file or touch an instance. The executor (M4-1) consumes [PlannedStep] and
//! maps Maven coordinates / installer entries to real paths.
//!
//! `core` stays free of installer knowledge; this is the named installer owner
//! inside `orchestrator`.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

/// The two sides an install profile can describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerSide {
    Client,
    Server,
}

impl InstallerSide {
    pub fn text(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
        }
    }
}

/// One value from `install_profile.data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileValue {
    /// `[group:artifact:version:classifier@ext]`; the executor resolves it to
    /// a file under the library tree.
    Maven(String),
    /// A path inside the installer jar, e.g. `/data/client.lzma`.
    InstallerEntry(String),
    /// A literal, including the quoted form `'20230612.114412'`.
    Literal(String),
}

/// One data entry, per side. A missing side is not silently reused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataEntry {
    pub client: Option<ProfileValue>,
    pub server: Option<ProfileValue>,
}

/// One processor step. `sides` empty means both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerProcessor {
    pub jar: String,
    pub classpath: Vec<String>,
    pub args: Vec<String>,
    pub outputs: BTreeMap<String, String>,
    pub sides: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerProfile {
    pub spec: u32,
    pub minecraft: String,
    pub version: Option<String>,
    pub data: BTreeMap<String, DataEntry>,
    pub processors: Vec<InstallerProcessor>,
}

/// Fixed paths and version facts a plan needs before a process can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanContext<'a> {
    pub side: InstallerSide,
    pub root: &'a str,
    pub installer: &'a str,
    pub minecraft_jar: &'a str,
    pub minecraft_version: &'a str,
    pub library_dir: &'a str,
}

/// One resolved processor argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanArg {
    Text(String),
    /// A Maven coordinate the executor must map to a file path.
    Maven(String),
    /// A path inside the installer jar the executor must extract.
    InstallerEntry(String),
}

/// One expected output: a path and, when declared, its SHA-1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedOutput {
    pub target: PlanArg,
    pub sha1: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedStep {
    /// The tool artifact; its manifest names the main class.
    pub tool: String,
    pub classpath: Vec<String>,
    pub args: Vec<PlanArg>,
    pub outputs: Vec<PlannedOutput>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallerProfileError {
    UnsupportedSpec(u32),
    MissingField(&'static str),
    InvalidField { field: &'static str, reason: String },
    UnknownPlaceholder(String),
    MissingSideValue { key: String, side: InstallerSide },
    InvalidSide(String),
}

impl fmt::Display for InstallerProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSpec(spec) => {
                write!(f, "installer profile spec {spec} is not supported")
            }
            Self::MissingField(field) => write!(f, "installer profile has no {field}"),
            Self::InvalidField { field, reason } => {
                write!(f, "installer profile {field} is invalid: {reason}")
            }
            Self::UnknownPlaceholder(name) => {
                write!(
                    f,
                    "installer profile uses an unknown placeholder {{{name}}}"
                )
            }
            Self::MissingSideValue { key, side } => {
                write!(
                    f,
                    "installer data {key} has no value for side {}",
                    side.text()
                )
            }
            Self::InvalidSide(side) => write!(f, "installer processor side {side:?} is unknown"),
        }
    }
}

impl std::error::Error for InstallerProfileError {}

impl InstallerProfile {
    pub fn parse(json: &Value) -> Result<Self, InstallerProfileError> {
        let spec = json
            .get("spec")
            .and_then(Value::as_u64)
            .ok_or(InstallerProfileError::MissingField("spec"))?;
        let spec = u32::try_from(spec).map_err(|_| InstallerProfileError::InvalidField {
            field: "spec",
            reason: format!("{spec} is too large"),
        })?;
        if !matches!(spec, 0 | 1) {
            return Err(InstallerProfileError::UnsupportedSpec(spec));
        }
        let minecraft = string_field(json, "minecraft")?;
        let version = json
            .get("version")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .map(str::to_string);
        let data = parse_data(json.get("data"))?;
        let processors = parse_processors(json.get("processors"))?;
        Ok(Self {
            spec,
            minecraft,
            version,
            data,
            processors,
        })
    }

    /// The steps that apply to one side. A processor with no `sides` runs on
    /// both sides; a `server`-only processor is never silently run for a
    /// client install.
    pub fn steps_for(&self, side: InstallerSide) -> Vec<&InstallerProcessor> {
        self.processors
            .iter()
            .filter(|processor| {
                processor.sides.is_empty()
                    || processor
                        .sides
                        .iter()
                        .any(|declared| declared == side.text())
            })
            .collect()
    }

    /// Resolve the steps for a side into the commands M4-1 will execute.
    pub fn plan(
        &self,
        context: &PlanContext<'_>,
    ) -> Result<Vec<PlannedStep>, InstallerProfileError> {
        if context.minecraft_version.trim() != self.minecraft {
            return Err(InstallerProfileError::InvalidField {
                field: "minecraft",
                reason: format!(
                    "profile is for {}, not {}",
                    self.minecraft, context.minecraft_version
                ),
            });
        }
        let mut planned = Vec::new();
        for processor in self.steps_for(context.side) {
            let args = processor
                .args
                .iter()
                .map(|token| self.resolve_token(token, context))
                .collect::<Result<Vec<_>, _>>()?;
            let outputs = processor
                .outputs
                .iter()
                .map(|(target, sha1)| {
                    Ok(PlannedOutput {
                        target: self.resolve_token(target, context)?,
                        sha1: match self.resolve_token(sha1, context)? {
                            PlanArg::Text(text) if text.is_empty() => None,
                            PlanArg::Text(text) => Some(text),
                            _ => {
                                return Err(InstallerProfileError::InvalidField {
                                    field: "outputs",
                                    reason: "an output checksum must be a literal".to_string(),
                                })
                            }
                        },
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            planned.push(PlannedStep {
                tool: processor.jar.clone(),
                classpath: processor.classpath.clone(),
                args,
                outputs,
            });
        }
        Ok(planned)
    }

    fn resolve_token(
        &self,
        token: &str,
        context: &PlanContext<'_>,
    ) -> Result<PlanArg, InstallerProfileError> {
        let token = token.trim();
        // Some profiles write a Maven coordinate or installer entry directly
        // in an argument instead of through a `{DATA}` placeholder.
        if let Some(inner) = token
            .strip_prefix('[')
            .and_then(|text| text.strip_suffix(']'))
        {
            return Ok(PlanArg::Maven(inner.trim().to_string()));
        }
        if let Some(entry) = token
            .strip_prefix('/')
            .filter(|entry| entry.starts_with("data/"))
        {
            return Ok(PlanArg::InstallerEntry(entry.to_string()));
        }
        // A token that is exactly one placeholder keeps its value kind, so the
        // executor can map a Maven coordinate or an installer entry to a path.
        if let Some(name) = single_placeholder(token) {
            return self.resolve_value(name, context);
        }
        // Mixed text is rendered to a string; a Maven coordinate in the middle
        // of a path must not silently look like a literal.
        let mut rendered = String::with_capacity(token.len());
        let mut rest = token;
        while let Some(start) = rest.find('{') {
            rendered.push_str(&rest[..start]);
            let Some(end) = rest[start..].find('}') else {
                return Err(InstallerProfileError::InvalidField {
                    field: "args",
                    reason: format!("unclosed placeholder in {token:?}"),
                });
            };
            let name = &rest[start + 1..start + end];
            let value = self.resolve_value(name, context)?;
            match value {
                PlanArg::Text(text) => rendered.push_str(&text),
                PlanArg::Maven(coordinate) => rendered.push_str(&format!("[{coordinate}]")),
                PlanArg::InstallerEntry(entry) => rendered.push_str(&entry),
            }
            rest = &rest[start + end + 1..];
        }
        rendered.push_str(rest);
        Ok(PlanArg::Text(rendered))
    }

    fn resolve_value(
        &self,
        name: &str,
        context: &PlanContext<'_>,
    ) -> Result<PlanArg, InstallerProfileError> {
        let fixed = match name {
            "ROOT" => Some(context.root),
            "INSTALLER" => Some(context.installer),
            "MINECRAFT_JAR" => Some(context.minecraft_jar),
            "MINECRAFT_VERSION" => Some(context.minecraft_version),
            "LIBRARY_DIR" => Some(context.library_dir),
            "SIDE" => Some(context.side.text()),
            _ => None,
        };
        if let Some(text) = fixed {
            return Ok(PlanArg::Text(text.to_string()));
        }
        let Some(entry) = self.data.get(name) else {
            return Err(InstallerProfileError::UnknownPlaceholder(name.to_string()));
        };
        let value = match context.side {
            InstallerSide::Client => entry.client.as_ref(),
            InstallerSide::Server => entry.server.as_ref(),
        }
        .ok_or_else(|| InstallerProfileError::MissingSideValue {
            key: name.to_string(),
            side: context.side,
        })?;
        Ok(match value {
            ProfileValue::Maven(coordinate) => PlanArg::Maven(coordinate.clone()),
            ProfileValue::InstallerEntry(entry) => PlanArg::InstallerEntry(entry.clone()),
            ProfileValue::Literal(text) => PlanArg::Text(text.clone()),
        })
    }
}

fn single_placeholder(token: &str) -> Option<&str> {
    let inner = token.strip_prefix('{')?.strip_suffix('}')?;
    (!inner.contains('{') && !inner.contains('}')).then_some(inner)
}

fn string_field(json: &Value, field: &'static str) -> Result<String, InstallerProfileError> {
    json.get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or(InstallerProfileError::MissingField(field))
}

fn parse_data(value: Option<&Value>) -> Result<BTreeMap<String, DataEntry>, InstallerProfileError> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    let object = value
        .as_object()
        .ok_or(InstallerProfileError::InvalidField {
            field: "data",
            reason: "not an object".to_string(),
        })?;
    let mut data = BTreeMap::new();
    for (key, raw) in object {
        let entry = if let Some(object) = raw.as_object() {
            DataEntry {
                client: object.get("client").map(parse_value).transpose()?,
                server: object.get("server").map(parse_value).transpose()?,
            }
        } else {
            // Older profiles write one string used by both sides.
            let value = parse_value(raw)?;
            DataEntry {
                client: Some(value.clone()),
                server: Some(value),
            }
        };
        data.insert(key.clone(), entry);
    }
    Ok(data)
}

fn parse_processors(
    value: Option<&Value>,
) -> Result<Vec<InstallerProcessor>, InstallerProfileError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or(InstallerProfileError::InvalidField {
            field: "processors",
            reason: "not an array".to_string(),
        })?;
    let mut processors = Vec::with_capacity(array.len());
    for item in array {
        let jar = string_field(item, "jar")?;
        let classpath = string_array(item, "classpath")?;
        let args = string_array(item, "args")?;
        let outputs = match item.get("outputs") {
            None => BTreeMap::new(),
            Some(outputs) => {
                let object = outputs
                    .as_object()
                    .ok_or(InstallerProfileError::InvalidField {
                        field: "outputs",
                        reason: "not an object".to_string(),
                    })?;
                let mut map = BTreeMap::new();
                for (key, value) in object {
                    let value = value.as_str().ok_or(InstallerProfileError::InvalidField {
                        field: "outputs",
                        reason: "a checksum is not a string".to_string(),
                    })?;
                    map.insert(key.clone(), value.to_string());
                }
                map
            }
        };
        let sides = match item.get("sides") {
            None => Vec::new(),
            Some(sides) => {
                let array = sides
                    .as_array()
                    .ok_or(InstallerProfileError::InvalidField {
                        field: "sides",
                        reason: "not an array".to_string(),
                    })?;
                let mut list = Vec::with_capacity(array.len());
                for side in array {
                    let side = side.as_str().ok_or(InstallerProfileError::InvalidField {
                        field: "sides",
                        reason: "a side is not a string".to_string(),
                    })?;
                    if side != "client" && side != "server" {
                        return Err(InstallerProfileError::InvalidSide(side.to_string()));
                    }
                    list.push(side.to_string());
                }
                list
            }
        };
        processors.push(InstallerProcessor {
            jar,
            classpath,
            args,
            outputs,
            sides,
        });
    }
    Ok(processors)
}

fn string_array(item: &Value, field: &'static str) -> Result<Vec<String>, InstallerProfileError> {
    match item.get(field) {
        None => Ok(Vec::new()),
        Some(value) => {
            let array = value
                .as_array()
                .ok_or(InstallerProfileError::InvalidField {
                    field,
                    reason: "not an array".to_string(),
                })?;
            array
                .iter()
                .map(|value| {
                    value.as_str().map(str::to_string).ok_or_else(|| {
                        InstallerProfileError::InvalidField {
                            field,
                            reason: "an entry is not a string".to_string(),
                        }
                    })
                })
                .collect()
        }
    }
}

fn parse_value(value: &Value) -> Result<ProfileValue, InstallerProfileError> {
    let Some(text) = value.as_str() else {
        return Err(InstallerProfileError::InvalidField {
            field: "data",
            reason: "a value is not a string".to_string(),
        });
    };
    Ok(parse_value_text(text))
}

fn parse_value_text(text: &str) -> ProfileValue {
    let text = text.trim();
    if let Some(inner) = text
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'))
    {
        return ProfileValue::Maven(inner.trim().to_string());
    }
    if let Some(entry) = text
        .strip_prefix('/')
        .filter(|entry| entry.starts_with("data/"))
    {
        return ProfileValue::InstallerEntry(entry.to_string());
    }
    if let Some(literal) = text
        .strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
    {
        return ProfileValue::Literal(literal.to_string());
    }
    ProfileValue::Literal(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(value: Value) -> InstallerProfile {
        InstallerProfile::parse(&value).expect("profile parses")
    }

    #[test]
    fn a_profile_accepts_known_specs_and_requires_a_game_version() {
        let missing = InstallerProfile::parse(&serde_json::json!({}));
        assert_eq!(missing, Err(InstallerProfileError::MissingField("spec")));
        let legacy = InstallerProfile::parse(&serde_json::json!({
            "spec": 0,
            "minecraft": "1.12.2", "data": {}, "processors": []
        }))
        .unwrap();
        assert_eq!(legacy.spec, 0);
        assert!(legacy.processors.is_empty());
        let future = InstallerProfile::parse(&serde_json::json!({"spec": 2}));
        assert_eq!(future, Err(InstallerProfileError::UnsupportedSpec(2)));
        let no_game = InstallerProfile::parse(&serde_json::json!({ "spec": 1 }));
        assert_eq!(
            no_game,
            Err(InstallerProfileError::MissingField("minecraft"))
        );
    }

    #[test]
    fn data_values_keep_their_kind() {
        assert_eq!(
            parse_value_text("[net.minecraft:client:1.20.1:slim]"),
            ProfileValue::Maven("net.minecraft:client:1.20.1:slim".to_string())
        );
        assert_eq!(
            parse_value_text("/data/client.lzma"),
            ProfileValue::InstallerEntry("data/client.lzma".to_string())
        );
        assert_eq!(
            parse_value_text("'20230612.114412'"),
            ProfileValue::Literal("20230612.114412".to_string())
        );
        assert_eq!(
            parse_value_text("20230612.114412"),
            ProfileValue::Literal("20230612.114412".to_string())
        );
    }

    #[test]
    fn server_only_steps_are_not_planned_for_a_client() {
        let profile = profile(serde_json::json!({
            "spec": 1,
            "minecraft": "1.20.1",
            "processors": [
                { "jar": "a:1", "sides": ["server"], "args": [] },
                { "jar": "b:1", "sides": ["client"], "args": [] },
                { "jar": "c:1", "args": [] }
            ]
        }));
        assert_eq!(profile.steps_for(InstallerSide::Server).len(), 2);
        assert_eq!(profile.steps_for(InstallerSide::Client).len(), 2);
    }

    #[test]
    fn an_unknown_placeholder_is_refused() {
        let profile = profile(serde_json::json!({
            "spec": 1,
            "minecraft": "1.20.1",
            "processors": [{ "jar": "a:1", "args": ["{NOPE}"] }]
        }));
        let context = PlanContext {
            side: InstallerSide::Client,
            root: "C:/game",
            installer: "C:/installer.jar",
            minecraft_jar: "C:/game/versions/1.20.1/1.20.1.jar",
            minecraft_version: "1.20.1",
            library_dir: "C:/game/libraries",
        };
        assert_eq!(
            profile.plan(&context),
            Err(InstallerProfileError::UnknownPlaceholder(
                "NOPE".to_string()
            ))
        );
    }

    #[test]
    fn a_side_specific_data_value_must_exist() {
        let profile = profile(serde_json::json!({
            "spec": 1,
            "minecraft": "1.20.1",
            "data": { "ONLY_SERVER": { "server": "x" } },
            "processors": [{ "jar": "a:1", "args": ["{ONLY_SERVER}"] }]
        }));
        let context = PlanContext {
            side: InstallerSide::Client,
            root: "C:/game",
            installer: "C:/installer.jar",
            minecraft_jar: "C:/game/versions/1.20.1/1.20.1.jar",
            minecraft_version: "1.20.1",
            library_dir: "C:/game/libraries",
        };
        assert_eq!(
            profile.plan(&context),
            Err(InstallerProfileError::MissingSideValue {
                key: "ONLY_SERVER".to_string(),
                side: InstallerSide::Client
            })
        );
    }
}
