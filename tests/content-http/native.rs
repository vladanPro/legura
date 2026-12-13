use axonyx_runtime::native::{AxNativeError, AxNativeRegistry};
use legura::content_preparation::{prepare_content_form, ContentFormInput};

pub fn register(registry: &mut AxNativeRegistry) -> Result<(), AxNativeError> {
    legura::spark_settings::register(
        registry,
        &axonyx_runtime::backend::AxEnv::from_env(),
        &std::env::current_dir().map_err(|_| AxNativeError::Rejected)?,
    )?;
    legura::bricktory::register(
        registry,
        &axonyx_runtime::backend::AxEnv::new(),
        std::path::Path::new("."),
        false,
    )?;
    legura::authorization::register(registry)?;
    legura::media_config::register_availability(
        registry,
        &axonyx_runtime::backend::AxEnv::from_env(),
        &std::env::current_dir().map_err(|_| AxNativeError::Rejected)?,
    )?;
    legura::pagination::register(registry)?;
    legura::post_dates::register(registry)?;
    legura::media_config::register_published_reads(
        registry,
        &axonyx_runtime::backend::AxEnv::from_env(),
        &std::env::current_dir().map_err(|_| AxNativeError::Rejected)?,
    )?;
    legura::content_loading::register(registry)?;
    legura::content_rendering::register(registry)?;
    legura::public_metadata::register(registry)?;
    registry.register("legura.content.prepare", |input: ContentFormInput| {
        Ok::<_, ()>(prepare_content_form(input))
    })
}
