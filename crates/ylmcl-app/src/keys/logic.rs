use super::{Action, Change, File, Review, Slots};
use std::collections::{BTreeMap, BTreeSet};

// Values verified in MaLiLib ScanCodes. Prefer the target spelling even when
// the new reader can accept the old one. Never shorten an unknown chord.
const ALIASES: &[(&str, &str)] = &[
    ("BUTTON_1", "MOUSE_LEFT"),
    ("BUTTON_2", "MOUSE_RIGHT"),
    ("BUTTON_3", "MOUSE_MIDDLE"),
    ("BUTTON_4", "MOUSE_BACK"),
    ("BUTTON_5", "MOUSE_FORWARD"),
    ("BUTTON_6", "MOUSE_EXTRA_3"),
    ("BUTTON_7", "MOUSE_EXTRA_4"),
    ("BUTTON_8", "MOUSE_EXTRA_5"),
    ("KP_SUBTRACT", "KP_MINUS"),
    ("KP_ADD", "KP_PLUS"),
    ("KP_EQUAL", "KP_EQUALS"),
    ("ENTER", "RETURN"),
    ("GRAVE_ACCENT", "GRAVE"),
    ("LEFT_SUPER", "LEFT_GUI"),
    ("RIGHT_SUPER", "RIGHT_GUI"),
];
fn number(s: &str, max: u8) -> bool {
    s.parse::<u8>()
        .is_ok_and(|n| n > 0 && n <= max && n.to_string() == s)
}
fn standard(s: &str) -> bool {
    (s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric())
        || s.strip_prefix('F').is_some_and(|n| number(n, 24))
        || s.strip_prefix("KP_")
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        || matches!(
            s,
            "SPACE"
                | "TAB"
                | "ESCAPE"
                | "BACKSPACE"
                | "DELETE"
                | "INSERT"
                | "HOME"
                | "END"
                | "PAGE_UP"
                | "PAGE_DOWN"
                | "UP"
                | "DOWN"
                | "LEFT"
                | "RIGHT"
                | "LEFT_CONTROL"
                | "RIGHT_CONTROL"
                | "LEFT_ALT"
                | "RIGHT_ALT"
                | "LEFT_SHIFT"
                | "RIGHT_SHIFT"
                | "MINUS"
                | "COMMA"
                | "PERIOD"
                | "SLASH"
                | "BACKSLASH"
                | "SEMICOLON"
                | "APOSTROPHE"
                | "CAPS_LOCK"
                | "KP_MULTIPLY"
                | "KP_DIVIDE"
                | "KP_ENTER"
        )
}
fn single(token: &str) -> Option<&str> {
    ALIASES
        .iter()
        .find(|(a, b)| token == *a || token == *b)
        .map(|(_, b)| *b)
        .or_else(|| standard(token).then_some(token))
}
fn vanilla(value: &str) -> Option<String> {
    if value == "key.keyboard.unknown" {
        return Some(String::new());
    }
    if let Some(button) = value.strip_prefix("key.mouse.") {
        let i = match button {
            "left" => 1,
            "right" => 2,
            "middle" => 3,
            v if number(v, 8) => v.parse().ok()?,
            _ => return None,
        };
        return Some(ALIASES[i - 1].1.into());
    }
    let name = value.strip_prefix("key.keyboard.")?;
    if !name
        .bytes()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.')
    {
        return None;
    }
    let name = name
        .to_ascii_uppercase()
        .replace('.', "_")
        .replace("KEYPAD_", "KP_");
    single(&name).map(str::to_string)
}
pub(super) fn normalize(file: File, value: &str) -> Option<String> {
    if value.len() > 128 || value.chars().any(char::is_control) {
        return None;
    }
    if file == File::Options {
        return vanilla(value);
    }
    if value.is_empty() {
        return Some(String::new());
    }
    let mut tokens = Vec::new();
    for t in value.split(',') {
        let name = single(t.trim())?;
        if tokens.len() >= 8 || tokens.contains(&name) {
            return None;
        }
        tokens.push(name);
    }
    Some(tokens.join(","))
}
fn spelling(canonical: &str, modern: bool) -> String {
    if modern {
        return canonical.to_string();
    }
    canonical
        .split(',')
        .map(|s| ALIASES.iter().find(|(_, b)| s == *b).map_or(s, |(a, _)| *a))
        .collect::<Vec<_>>()
        .join(",")
}
fn pretty(canonical: &str) -> String {
    if canonical.is_empty() {
        return "未绑定".into();
    }
    canonical
        .split(',')
        .map(|s| match s {
            "LEFT_ALT" => "左 Alt",
            "LEFT_CONTROL" => "左 Ctrl",
            "LEFT_SHIFT" => "左 Shift",
            "RIGHT_ALT" => "右 Alt",
            "RIGHT_CONTROL" => "右 Ctrl",
            "RIGHT_SHIFT" => "右 Shift",
            "MOUSE_LEFT" => "鼠标左键",
            "MOUSE_RIGHT" => "鼠标右键",
            "MOUSE_MIDDLE" => "鼠标中键",
            "MOUSE_BACK" => "鼠标侧键 4",
            "MOUSE_FORWARD" => "鼠标侧键 5",
            "SPACE" => "空格",
            "RETURN" => "回车",
            "KP_MINUS" => "小键盘 −",
            "KP_PLUS" => "小键盘 +",
            _ => s,
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

impl Action {
    pub(super) fn label(&self) -> String {
        if let Some(n) = self
            .2
            .strip_prefix("key_key.hotbar.")
            .filter(|n| number(n, 9))
        {
            return format!("快捷栏第 {n} 格");
        }
        let name = match self.2.as_str() {
            "key_key.playerlist" => "玩家列表",
            "key_key.command" => "输入命令",
            "key_key.fullscreen" => "切换全屏",
            "key_key.screenshot" => "截图",
            "key_key.advancements" => "进度",
            "key_key.smoothCamera" => "平滑视角",
            "key_key.spectatorOutlines" => "高亮旁观目标",
            "easyPlaceToggle" => "切换轻松放置",
            "easyPlaceFirst" => "优先轻松放置",
            "cloneSelection" => "复制选区",
            "deleteSelectionBox" => "删除选区框",
            "executeOperation" => "执行当前操作",
            "layerModeNext" => "下一种分层模式",
            "layerModePrevious" => "上一种分层模式",
            "layerSetHere" => "以当前位置为图层",
            "moveEntireSelection" => "移动整个选区",
            "openGuiAreaSettings" => "选区设置",
            "openGuiLoadedSchematics" => "已加载的投影",
            "openGuiSchematicProjects" => "投影项目",
            "openGuiSelectionManager" => "选区管理",
            "operationModeChangeModifier" => "切换操作模式的辅助键",
            "pickBlockFirst" => "选取首个方块",
            "pickBlockLast" => "选取末个方块",
            "pickBlockToggle" => "切换方块选取",
            "renderInfoOverlay" => "显示方块信息",
            "renderOverlayThroughBlocks" => "透过方块显示叠加层",
            "rerenderSchematic" => "重新渲染投影",
            "saveAreaAsInMemorySchematic" => "将选区暂存为投影",
            "saveAreaAsSchematicToFile" => "将选区保存到文件",
            "schematicPlacementRotation" => "旋转投影",
            "schematicPlacementMirror" => "镜像投影",
            "selectionModeCycle" => "切换选区模式",
            "selectionGrow" => "扩大选区",
            "selectionShrink" => "缩小选区",
            "setAreaOrigin" => "设置选区原点",
            "setSelectionBoxPosition1" => "设置选区起点",
            "setSelectionBoxPosition2" => "设置选区终点",
            "toggleAreaSelectionBoxesRendering" => "切换选区框显示",
            "togglePlacementBoxesRendering" => "切换放置框显示",
            "toggleInfoOverlayRendering" => "切换信息叠加层",
            "toggleSchematicBlockRendering" => "切换投影方块显示",
            "unloadCurrentSchematic" => "卸载当前投影",
            "toolEnabledToggle" => "切换工具开关",
            "toolSelectElements" => "选取元素",
            "tweakFastBlockPlacement" => "快速放置方块",
            "tweakFastLeftClick" => "快速左键",
            "tweakFlexibleBlockPlacement" => "灵活放置",
            "tweakAccurateBlockPlacement" => "精确放置",
            "tweakAutoSwitchElytra" => "自动切换鞘翅",
            "tweakAutoSwitchRockets" => "自动切换烟花火箭",
            "tweakBreakingRestriction" => "限制挖掘方向",
            "tweakHandRestock" => "自动补充手中物品",
            "tweakHoldAttack" => "持续攻击",
            "tweakHoldUse" => "持续使用",
            "tweakFlySpeed" => "飞行速度",
            "tweakInventoryPreview" => "切换物品栏预览",
            "tweakHotbarScroll" | "hotbarScroll" => "滚动快捷栏",
            "tweakHotbarSwap" => "交换快捷栏",
            "swapElytraChestplate" => "切换鞘翅与胸甲",
            "swapSpyglassAndActivate" => "切换并使用望远镜",
            "copySignText" => "复制告示牌文字",
            "writeMapsAsImages" => "将地图保存为图片",
            "zoomActivate" => "启用缩放",
            "playerInventoryPeek" => "查看玩家物品栏",
            "coordinates" => "坐标显示",
            "moveItems" => "移动物品",
            "key_key.forward" => "前进",
            "key_key.back" => "后退",
            "key_key.left" => "向左",
            "key_key.right" => "向右",
            "key_key.jump" => "跳跃",
            "key_key.sneak" => "潜行",
            "key_key.sprint" => "疾跑",
            "key_key.inventory" => "物品栏",
            "key_key.drop" => "丢弃物品",
            "key_key.attack" => "攻击",
            "key_key.use" => "使用物品",
            "key_key.chat" => "聊天",
            "key_key.swapOffhand" => "交换副手物品",
            "key_key.pickItem" => "选取方块",
            "key_key.togglePerspective" => "切换视角",
            "openGuiMainMenu" => "投影主菜单",
            "openGuiMaterialList" => "材料列表",
            "openGuiSettings" | "openConfigGui" | "openGuiConfigs" => "打开设置",
            "openGuiPlacementSettings" => "放置设置",
            "openGuiSchematicPlacements" => "投影放置列表",
            "openGuiSchematicVerifier" => "投影验证器",
            "layerNext" => "下一层",
            "layerPrevious" => "上一层",
            "toggleSchematicRendering" => "切换投影渲染",
            "toggleAllRendering" => "切换全部渲染",
            "easyPlaceUseKey" => "轻松放置",
            "toolPlaceCorner1" => "选择第一个角点",
            "toolPlaceCorner2" => "选择第二个角点",
            "tweakFreeCamera" => "自由视角",
            "tweakFastRightClick" => "快速右键",
            "inventoryPreview" => "预览物品栏",
            "freeCameraPlayerMovement" => "自由视角下移动玩家",
            "togglePlacementRestriction" => "切换放置限制",
            "addSelectionBox" => "新增选区",
            "openCameraPresetEditorGui" => "相机预设",
            _ => self.2.strip_prefix("key_").unwrap_or(&self.2),
        };
        name.to_owned()
    }
    // Reference defaults are suggestions, never evidence that a user has
    // not intentionally chosen the same value. Unmatched actions are manual.
    fn reference(&self, version: &str) -> Option<&'static str> {
        if self.0 != File::Options && !matches!(version, "1.21" | "1.21.4" | "26.3") {
            return None;
        }
        Some(match (self.0, self.1.as_str(), self.2.as_str()) {
            (File::Options, "", s) => match s {
                "key_key.forward" => "W",
                "key_key.back" => "S",
                "key_key.left" => "A",
                "key_key.right" => "D",
                "key_key.jump" => "SPACE",
                "key_key.inventory" => "E",
                "key_key.drop" => "Q",
                "key_key.sneak" => "LEFT_SHIFT",
                "key_key.sprint" => "LEFT_CONTROL",
                "key_key.chat" => "T",
                "key_key.swapOffhand" => "F",
                "key_key.attack" => "MOUSE_LEFT",
                "key_key.use" => "MOUSE_RIGHT",
                "key_key.pickItem" => "MOUSE_MIDDLE",
                _ => return None,
            },
            (File::Litematica, "Hotkeys", s) => match s {
                "openGuiMainMenu" => "M",
                "openGuiMaterialList" => "M,L",
                "openGuiSettings" => "M,C",
                "openGuiSchematicPlacements" => "M,P",
                "toggleSchematicRendering" => "M,G",
                "toggleAllRendering" => "M,R",
                "openGuiPlacementSettings" => "KP_MINUS",
                "layerNext" => "PAGE_UP",
                "layerPrevious" => "PAGE_DOWN",
                "easyPlaceUseKey" => "MOUSE_RIGHT",
                "toolPlaceCorner1" => "MOUSE_LEFT",
                "toolPlaceCorner2" => "MOUSE_RIGHT",
                "addSelectionBox" => "M,A",
                _ => return None,
            },
            (File::Tweakeroo, "GenericHotkeys", "openConfigGui") => "X,C",
            _ => return None,
        })
    }
}
#[derive(Clone)]
pub(super) struct Occupant {
    key: String,
    context: String,
    strict: bool,
    name: String,
    index: Option<usize>,
}
fn subset(a: &str, b: &str) -> bool {
    a.split(',').all(|key| b.split(',').any(|v| v == key))
}
impl Review {
    pub(super) fn compare(&mut self, source: &Slots, target: &Slots, modern: bool) {
        for (action, here) in target {
            let prior = source.get(action);
            let skipped = || {
                format!(
                    "{} / {}　按键格式无法完整转换",
                    action.0.name(),
                    action.label()
                )
            };
            if prior.is_none() {
                self.target_only += 1;
            }
            let Some(old) = normalize(action.0, &here.value) else {
                if prior.is_some() {
                    self.omitted.push(skipped())
                }
                continue;
            };
            let mut occupant = Occupant {
                key: old.clone(),
                context: here
                    .rules
                    .as_ref()
                    .and_then(|v| v["context"].as_str())
                    .unwrap_or("")
                    .into(),
                strict: here
                    .rules
                    .as_ref()
                    .and_then(|v| v["allow_extra_keys"].as_bool())
                    == Some(false),
                name: format!("{} / {}", action.0.name(), action.label()),
                index: None,
            };
            if let Some(prior) = prior {
                match normalize(action.0, &prior.value) {
                    None => self.omitted.push(skipped()),
                    Some(key) if key == old => self.same += 1,
                    Some(key) => {
                        let encoded = if action.0 == File::Options {
                            prior.value.clone()
                        } else {
                            spelling(&key, modern)
                        };
                        let custom = action.reference(&self.target.version) != Some(old.as_str());
                        let reason = if key.is_empty() {
                            Some("将取消绑定")
                        } else if here.rules != prior.rules {
                            Some("保留目标触发规则")
                        } else if custom {
                            Some("目标键位没有可靠默认值或已更改")
                        } else {
                            None
                        };
                        occupant.index = Some(self.rows.len());
                        self.rows.push(Change {
                            action: action.clone(),
                            was: pretty(&old),
                            now: pretty(&key),
                            encoded,
                            key,
                            reason,
                        });
                    }
                }
            }
            self.occupants.push(occupant);
        }
        for action in source.keys().filter(|a| !target.contains_key(*a)) {
            self.omitted.push(format!(
                "{} / {}　目标游戏无对应项",
                action.0.name(),
                action.label()
            ));
        }
    }
    pub fn suggested(&self) -> BTreeSet<usize> {
        let mut chosen: BTreeSet<_> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| row.reason.is_none().then_some(i))
            .collect();
        // Dropping a candidate restores its previous binding. Also check
        // the untouched layout before suggesting a set of changes.
        let original = self.conflicts_in(&chosen, &BTreeSet::new());
        chosen.retain(|i| !original.contains_key(i));
        let risks = self.conflicts(&chosen);
        chosen.retain(|i| !risks.contains_key(i));
        chosen
    }
    pub fn conflicts(&self, selected: &BTreeSet<usize>) -> BTreeMap<usize, String> {
        self.conflicts_in(selected, selected)
    }
    fn conflicts_in(
        &self,
        candidates: &BTreeSet<usize>,
        selected: &BTreeSet<usize>,
    ) -> BTreeMap<usize, String> {
        // Index by physical key. Unrelated bindings cannot overlap.
        let mut by_key: BTreeMap<&str, Vec<(&Occupant, &str)>> = BTreeMap::new();
        for item in &self.occupants {
            let binding = item
                .index
                .filter(|i| selected.contains(i))
                .map_or(&item.key, |i| &self.rows[i].key);
            if !binding.is_empty() {
                for part in binding.split(',') {
                    by_key.entry(part).or_default().push((item, binding));
                }
            }
        }
        let mut warnings = BTreeMap::new();
        for me in &self.occupants {
            let Some(idx) = me.index.filter(|i| candidates.contains(i)) else {
                continue;
            };
            let key = &self.rows[idx].key;
            if key.is_empty() {
                continue;
            }
            let mut possible = None;
            for (other, value) in key
                .split(',')
                .filter_map(|part| by_key.get(part))
                .flatten()
                .copied()
            {
                if other.index == Some(idx)
                    || matches!(
                        (me.context.as_str(), other.context.as_str()),
                        ("GUI", "INGAME") | ("INGAME", "GUI")
                    )
                {
                    continue;
                }
                if key == value {
                    possible = Some(("同键", &other.name));
                    break;
                }
                if possible.is_none()
                    && ((!me.strict && subset(key, value)) || (!other.strict && subset(value, key)))
                {
                    possible = Some(("可能重叠", &other.name));
                }
            }
            if let Some((why, with)) = possible {
                warnings.insert(idx, format!("{why} · {with}"));
            }
        }
        warnings
    }
}
