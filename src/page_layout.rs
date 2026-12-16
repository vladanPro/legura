use axonyx_runtime::native::{AxNativeError, AxNativeRegistry};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct LayoutRequest {
    theme: String,
    requested: String,
}

#[derive(Deserialize, Serialize)]
struct PageLayout {
    layout: String,
    source: String,
    supports_wide: bool,
}

fn resolve(theme: &str, requested: &str) -> PageLayout {
    let supports_wide = matches!(theme, "editorial" | "dinamik");
    let theme_default = match theme {
        "dinamik" => Some("wide"),
        "default" | "editorial" | "legura" => Some("standard"),
        _ => None,
    };
    let (layout, source) = match requested {
        "standard" => ("standard", "page"),
        "wide" if supports_wide => ("wide", "page"),
        _ => match theme_default {
            Some(layout) => (layout, "theme"),
            None => ("standard", "legura"),
        },
    };
    PageLayout {
        layout: layout.into(),
        source: source.into(),
        supports_wide,
    }
}

pub fn register(registry: &mut AxNativeRegistry) -> Result<(), AxNativeError> {
    registry.register("legura.pages.resolve_layout", |input: LayoutRequest| {
        Ok::<_, ()>(resolve(&input.theme, &input.requested))
    })
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn resolves_override_then_theme_then_builtin() {
        assert_eq!(resolve("dinamik", "inherit").layout, "wide");
        assert_eq!(resolve("dinamik", "standard").source, "page");
        assert_eq!(resolve("editorial", "wide").layout, "wide");
        assert_eq!(resolve("default", "wide").layout, "standard");
        assert_eq!(resolve("default", "wide").source, "theme");
        assert_eq!(resolve("editorial", "wide").source, "page");
        assert_eq!(resolve("unknown", "bogus").source, "legura");
    }
}
