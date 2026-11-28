use super::litert::{
    Api, Delete, Handle, Owned, Status, api, c_text, checked, created, library, symbol,
};

use std::{
    ffi::{c_char, c_int, c_void},
    path::Path,
    ptr,
    sync::OnceLock,
};

pub const DIMENSIONS: usize = 256;
const MAX_INPUT_TOKENS: c_int = 256;
const INPUT_TEXT: c_int = 0;
const OVERFLOW_TRUNCATE: c_int = 1;
const BACKEND: &str = "cpu";
const INVALID_EMBEDDING: &str = "Invalid embedding";

struct EmbeddingApi {
    base: &'static Api,
    settings_create: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
        *mut Handle,
    ) -> Status,
    settings_max_input: unsafe extern "C" fn(Handle, c_int) -> Status,
    settings_cache_dir: unsafe extern "C" fn(Handle, *const c_char) -> Status,
    settings_delete: Delete,
    engine_create: unsafe extern "C" fn(Handle, *mut Handle) -> Status,
    engine_delete: Delete,
    options_create: unsafe extern "C" fn(*mut Handle) -> Status,
    options_normalize: unsafe extern "C" fn(Handle, bool) -> Status,
    options_output_size: unsafe extern "C" fn(Handle, c_int) -> Status,
    options_overflow: unsafe extern "C" fn(Handle, c_int) -> Status,
    options_delete: Delete,
    input_create: unsafe extern "C" fn(c_int, *const c_void, usize, *mut Handle) -> Status,
    input_delete: Delete,
    compute: unsafe extern "C" fn(Handle, *const Handle, usize, Handle, *mut Handle) -> Status,
    response_size: unsafe extern "C" fn(Handle, *mut usize) -> Status,
    response_values: unsafe extern "C" fn(Handle, *mut *const f32) -> Status,
    response_delete: Delete,
}

unsafe impl Send for EmbeddingApi {}
unsafe impl Sync for EmbeddingApi {}

impl EmbeddingApi {
    fn load(path: &Path) -> Result<Self, String> {
        let base = api(path)?;
        let handle = library(path)?;

        Ok(Self {
            base,
            settings_create: symbol(handle, "litert_lm_embedding_engine_settings_create")?,
            settings_max_input: symbol(
                handle,
                "litert_lm_embedding_engine_settings_set_max_input_length",
            )?,
            settings_cache_dir: symbol(
                handle,
                "litert_lm_embedding_engine_settings_set_cache_dir",
            )?,
            settings_delete: symbol(handle, "litert_lm_embedding_engine_settings_delete")?,
            engine_create: symbol(handle, "litert_lm_embedding_engine_create")?,
            engine_delete: symbol(handle, "litert_lm_embedding_engine_delete")?,
            options_create: symbol(handle, "litert_lm_embedding_options_create")?,
            options_normalize: symbol(handle, "litert_lm_embedding_options_set_normalize")?,
            options_output_size: symbol(handle, "litert_lm_embedding_options_set_output_size")?,
            options_overflow: symbol(
                handle,
                "litert_lm_embedding_options_set_input_overflow_strategy",
            )?,
            options_delete: symbol(handle, "litert_lm_embedding_options_delete")?,
            input_create: symbol(handle, "litert_lm_input_data_create")?,
            input_delete: symbol(handle, "litert_lm_input_data_delete")?,
            compute: symbol(handle, "litert_lm_embedding_engine_compute_embedding")?,
            response_size: symbol(handle, "litert_lm_embedding_response_get_size")?,
            response_values: symbol(handle, "litert_lm_embedding_response_get_values")?,
            response_delete: symbol(handle, "litert_lm_embedding_response_delete")?,
        })
    }
}

static EMBEDDING_API: OnceLock<Result<EmbeddingApi, String>> = OnceLock::new();

fn embedding_api(path: &Path) -> Result<&'static EmbeddingApi, String> {
    EMBEDDING_API
        .get_or_init(|| EmbeddingApi::load(path))
        .as_ref()
        .map_err(Clone::clone)
}

pub struct Embedder {
    api: &'static EmbeddingApi,
    raw: Handle,
    options: Owned,
}

unsafe impl Send for Embedder {}

impl Drop for Embedder {
    fn drop(&mut self) {
        unsafe { (self.api.engine_delete)(self.raw) };
    }
}

fn options(api: &EmbeddingApi) -> Result<Owned, String> {
    let base = api.base;
    let options = created(base, api.options_delete, |out| unsafe {
        (api.options_create)(out)
    })?;

    checked(base, unsafe { (api.options_normalize)(options.raw, true) })?;
    checked(base, unsafe {
        (api.options_output_size)(options.raw, DIMENSIONS as c_int)
    })?;
    checked(base, unsafe {
        (api.options_overflow)(options.raw, OVERFLOW_TRUNCATE)
    })?;

    Ok(options)
}

fn normalized(values: &[f32]) -> Result<Vec<f32>, String> {
    let length = values.iter().map(|v| v * v).sum::<f32>().sqrt();

    if values.len() != DIMENSIONS || !length.is_normal() || values.iter().any(|v| !v.is_finite()) {
        return Err(INVALID_EMBEDDING.into());
    }

    Ok(values.iter().map(|v| v / length).collect())
}

impl Embedder {
    pub fn load(library: &Path, model: &Path, cache: &Path) -> Result<Self, String> {
        let api = embedding_api(library)?;
        let base = api.base;
        let model = c_text(model.to_str().ok_or("Invalid model path")?)?;
        let backend = c_text(BACKEND)?;
        let cache = c_text(cache.to_str().ok_or("Invalid cache path")?)?;
        let settings = created(base, api.settings_delete, |out| unsafe {
            (api.settings_create)(
                model.as_ptr(),
                backend.as_ptr(),
                ptr::null(),
                ptr::null(),
                out,
            )
        })?;

        checked(base, unsafe {
            (api.settings_max_input)(settings.raw, MAX_INPUT_TOKENS)
        })?;
        checked(base, unsafe {
            (api.settings_cache_dir)(settings.raw, cache.as_ptr())
        })?;
        let options = options(api)?;
        let mut raw = ptr::null_mut();

        checked(base, unsafe { (api.engine_create)(settings.raw, &mut raw) })?;

        Ok(Self { api, raw, options })
    }

    pub fn embed(&self, text: &str) -> Result<Vec<f32>, String> {
        let api = self.api;
        let base = api.base;
        let input = created(base, api.input_delete, |out| unsafe {
            (api.input_create)(INPUT_TEXT, text.as_ptr().cast(), text.len(), out)
        })?;
        let inputs = [input.raw];
        let response = created(base, api.response_delete, |out| unsafe {
            (api.compute)(
                self.raw,
                inputs.as_ptr(),
                inputs.len(),
                self.options.raw,
                out,
            )
        })?;
        let mut size = 0;
        let mut values = ptr::null();

        checked(base, unsafe {
            (api.response_size)(response.raw, &mut size)
        })?;
        checked(base, unsafe {
            (api.response_values)(response.raw, &mut values)
        })?;

        if values.is_null() || size != DIMENSIONS {
            return Err(INVALID_EMBEDDING.into());
        }

        normalized(unsafe { std::slice::from_raw_parts(values, size) })
    }
}
