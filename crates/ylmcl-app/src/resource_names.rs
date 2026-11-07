//! Chinese display names and search aliases for commonly browsed projects.
//! Slugs identify projects; titles alone can collide. MC百科 IDs are recorded
//! only for checked links. The source remains authoritative for releases.

struct Name {
    slug: &'static str,
    zh: &'static str,
    mcmod: Option<u32>,
}

const NAMES: &[Name] = &[
    Name {
        slug: "sodium",
        zh: "钠",
        mcmod: Some(2785),
    },
    Name {
        slug: "lithium",
        zh: "锂",
        mcmod: Some(2292),
    },
    Name {
        slug: "entityculling",
        zh: "实体渲染机制优化",
        mcmod: Some(3629),
    },
    Name {
        slug: "ferrite-core",
        zh: "铁氧体磁芯",
        mcmod: Some(3888),
    },
    Name {
        slug: "modmenu",
        zh: "模组菜单",
        mcmod: None,
    },
    Name {
        slug: "create",
        zh: "机械动力",
        mcmod: Some(2021),
    },
    Name {
        slug: "journeymap",
        zh: "旅行地图",
        mcmod: Some(198),
    },
    Name {
        slug: "xaeros-minimap",
        zh: "Xaero 的小地图",
        mcmod: None,
    },
    Name {
        slug: "jei",
        zh: "JEI 物品管理器",
        mcmod: None,
    },
    Name {
        slug: "jade",
        zh: "玉",
        mcmod: None,
    },
    Name {
        slug: "farmers-delight",
        zh: "农夫乐事",
        mcmod: None,
    },
    Name {
        slug: "iris",
        zh: "虹膜光影加载器",
        mcmod: None,
    },
    Name {
        slug: "twilight-forest",
        zh: "暮色森林",
        mcmod: None,
    },
    Name {
        slug: "waystones",
        zh: "传送石碑",
        mcmod: None,
    },
    Name {
        slug: "mekanism",
        zh: "通用机械",
        mcmod: None,
    },
    Name {
        slug: "immersiveengineering",
        zh: "沉浸工程",
        mcmod: None,
    },
    Name {
        slug: "fabulously-optimized",
        zh: "卓越优化",
        mcmod: None,
    },
    Name {
        slug: "fresh-animations",
        zh: "新鲜动画",
        mcmod: None,
    },
    Name {
        slug: "complementary-reimagined",
        zh: "互补光影 · 重构版",
        mcmod: None,
    },
    Name {
        slug: "complementary-unbound",
        zh: "互补光影 · 无界版",
        mcmod: None,
    },
    Name {
        slug: "bsl-shaders",
        zh: "BSL 光影",
        mcmod: None,
    },
    Name {
        slug: "terralith",
        zh: "泰拉利斯",
        mcmod: None,
    },
];

pub(crate) fn search_term(input: &str) -> &str {
    let query = input.trim();
    if let Some(name) = NAMES.iter().find(|entry| entry.zh == query) {
        return name.slug;
    }
    // Short and ambiguous terms still go to the source, just like English.
    if query.chars().count() >= 2
        && query
            .chars()
            .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
    {
        let mut matches = NAMES.iter().filter(|entry| entry.zh.contains(query));
        if let Some(name) = matches.next() {
            if matches.next().is_none() {
                return name.slug;
            }
        }
    }
    query
}

pub(crate) fn labels(slug: &str) -> (Option<String>, Option<String>) {
    NAMES
        .iter()
        .find(|entry| entry.slug == slug)
        .map_or((None, None), |entry| {
            (
                Some(entry.zh.into()),
                entry
                    .mcmod
                    .map(|id| format!("https://www.mcmod.cn/class/{id}.html")),
            )
        })
}
