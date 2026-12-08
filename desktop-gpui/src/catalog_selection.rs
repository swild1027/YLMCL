//! Profile-owned source preferences. "All" follows capabilities; an explicit
//! set (including the empty set) keeps the user's intent across filter changes.
use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    *,
};
use serde::{Deserialize, Serialize};
use ylmcl_app::catalog_provider::CatalogProvider as Provider;
use ylmcl_contract::AcquisitionCategory as Category;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct ProviderSet(u16);

impl ProviderSet {
    const fn bit(provider: Provider) -> u16 {
        use Provider::*;
        1 << match provider {
            Modrinth => 0,
            CurseForge => 1,
            Hangar => 2,
            Ftb => 3,
            Technic => 4,
            AtLauncher => 5,
            Spigot => 6,
            Gtnh => 7,
        }
    }

    pub(crate) fn of(providers: impl IntoIterator<Item = Provider>) -> Self {
        Self(providers.into_iter().fold(0, |bits, p| bits | Self::bit(p)))
    }

    pub(crate) fn contains(self, provider: Provider) -> bool {
        self.0 & Self::bit(provider) != 0
    }

    fn toggle(self, provider: Provider) -> Self {
        Self(self.0 ^ Self::bit(provider))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Scope {
    Player(Category),
    ServerPlugin,
    ServerMod,
    ServerData,
    ServerPack,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Selections {
    // Default distinguishes an absent legacy preference from an explicit "all".
    player_mod: Choice,
    player_pack: Choice,
    player_resource: Choice,
    player_shader: Choice,
    player_data: Choice,
    server_plugin: Choice,
    server_mod: Choice,
    server_data: Choice,
    server_pack: Choice,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Choice {
    #[default]
    Default,
    All,
    Only(ProviderSet),
}

impl Choice {
    pub(crate) fn effective(self, available: &[Provider]) -> ProviderSet {
        ProviderSet::of(available.iter().copied().filter(|p| self.allows(*p)))
    }

    pub(crate) fn allows(self, provider: Provider) -> bool {
        match self {
            Self::Default | Self::All => true,
            Self::Only(set) => set.contains(provider),
        }
    }
}

impl Selections {
    fn slot(&mut self, scope: Scope) -> &mut Choice {
        use self::Scope::*;
        match scope {
            Player(Category::Modpack) => &mut self.player_pack,
            Player(Category::ResourcePack) => &mut self.player_resource,
            Player(Category::ShaderPack) => &mut self.player_shader,
            Player(Category::DataPack) => &mut self.player_data,
            Player(_) => &mut self.player_mod,
            ServerPlugin => &mut self.server_plugin,
            ServerMod => &mut self.server_mod,
            ServerData => &mut self.server_data,
            ServerPack => &mut self.server_pack,
        }
    }

    pub(crate) fn choice(mut self, scope: Scope, legacy: &str) -> Choice {
        let saved = *self.slot(scope);
        if saved == Choice::Default && matches!(scope, Scope::Player(_)) {
            return Provider::find(legacy)
                .map(|p| Choice::Only(ProviderSet::of([p])))
                .unwrap_or(Choice::All);
        }
        saved
    }

    pub(crate) fn set(&mut self, scope: Scope, choice: Choice) {
        *self.slot(scope) = choice;
    }
}

pub(crate) fn preference(scope: Scope, cx: &App) -> Choice {
    if let Some(choice) = cx
        .try_global::<crate::preferences::PreferenceOwner>()
        .and_then(|owner| owner.0.read(cx).pending_sources(scope))
    {
        return choice;
    }
    cx.try_global::<crate::preferences::Preferences>()
        .map(|p| p.sources.choice(scope, p.catalog.id()))
        .unwrap_or_default()
}

pub(crate) fn save(scope: Scope, choice: Choice, cx: &mut App) {
    use crate::preferences::{Change, PreferenceOwner};
    if let Some(owner) = cx.try_global::<PreferenceOwner>().map(|p| p.0.clone()) {
        owner.update(cx, |panel, cx| {
            panel.save(Change::CatalogProviders(scope, choice), cx)
        });
    }
}

pub(crate) fn controls<V: 'static>(
    id: &'static str,
    choice: Choice,
    available: &[Provider],
    eligible: &[Provider],
    apply: fn(&mut V, Choice, &mut Context<V>),
    cx: &Context<V>,
) -> Stateful<Div> {
    let explicit = match choice {
        Choice::Only(set) => set,
        _ => ProviderSet::of(available.iter().copied()),
    };
    let all = eligible.iter().all(|p| choice.allows(*p));
    div()
        .id(id)
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_1()
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("来源"),
        )
        .children(eligible.iter().map(|p| {
            let p = *p;
            Checkbox::new(SharedString::from(format!("{id}:{}", p.id())))
                .label(p.label())
                .checked(choice.allows(p))
                .on_click(cx.listener(move |view, _: &bool, _, cx| {
                    apply(view, Choice::Only(explicit.toggle(p)), cx);
                }))
        }))
        .child(
            Button::new(SharedString::from(format!("{id}:all")))
                .small()
                .ghost()
                .label(if all { "清空" } else { "全选" })
                .on_click(cx.listener(move |view, _, _, cx| {
                    apply(
                        view,
                        if all {
                            Choice::Only(ProviderSet::default())
                        } else {
                            Choice::All
                        },
                        cx,
                    );
                })),
        )
}
