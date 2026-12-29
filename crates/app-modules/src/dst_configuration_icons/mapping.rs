//! Native field names and atlas elements come from the same inventory as the
//! settings editor. Actual artwork is read from the installed server or cache.
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(super) struct Icon {
    pub atlas: &'static str,
    pub element: &'static str,
}

#[derive(Deserialize)]
struct Inventory<'a> {
    #[serde(borrow)]
    options: Vec<WorldOption<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorldOption<'a> {
    key: &'a str,
    image: &'a str,
    category: Category,
    locations: Vec<&'a str>,
    master_controlled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Category {
    Worldgen,
    Settings,
}

struct Catalog {
    by_key: HashMap<&'static str, Icon>,
    field_count: usize,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let inventory: Inventory<'static> = serde_json::from_str(include_str!(
        "../../../../modules/dontstarve/world-options.json"
    ))
    .expect("compiled DST world option inventory");
    let mut by_key = HashMap::with_capacity(inventory.options.len());
    let mut field_count = 0;
    for option in inventory.options {
        let atlas = match option.category {
            Category::Worldgen => "worldgen_customization",
            Category::Settings => "worldsettings_customization",
        };
        by_key.insert(
            option.key,
            Icon {
                atlas,
                element: option.image,
            },
        );
        // The cave editor inherits master-controlled options without a second field.
        field_count += usize::from(option.locations.contains(&"forest"))
            + usize::from(!option.master_controlled && option.locations.contains(&"cave"));
    }
    Catalog {
        by_key,
        field_count,
    }
});

pub(super) fn icon(native_key: &str) -> Option<Icon> {
    CATALOG.by_key.get(native_key).copied()
}

pub(super) fn field_count() -> usize {
    CATALOG.field_count
}
