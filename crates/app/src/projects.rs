//! The library, presets and settings.

use anyhow::Result;
use serde_json::{Value, json};

use crate::call::Call;
use crate::router::Context;

pub fn all(context: &Context, _call: &Call) -> Result<Value> {
    Ok(Value::Array(context.state.library.all()?))
}

pub fn save(context: &Context, call: &Call) -> Result<Value> {
    context.state.library.save(call.get(0)?)
}

pub fn delete(context: &Context, call: &Call) -> Result<Value> {
    context.state.library.delete(&call.get::<String>(0)?)?;
    Ok(Value::Null)
}

pub fn presets(context: &Context, _call: &Call) -> Result<Value> {
    Ok(Value::Array(context.state.presets.list()))
}

pub fn save_preset(context: &Context, call: &Call) -> Result<Value> {
    context.state.presets.save(call.get(0)?)
}

pub fn delete_preset(context: &Context, call: &Call) -> Result<Value> {
    context.state.presets.delete(&call.get::<String>(0)?)?;
    Ok(Value::Null)
}

pub fn settings(context: &Context, _call: &Call) -> Result<Value> {
    Ok(context.state.settings.load())
}

pub fn save_settings(context: &Context, call: &Call) -> Result<Value> {
    context.state.settings.save(&call.get::<Value>(0)?)
}

/// What the page needs to decide on showing what is new.
pub fn launch(context: &Context) -> Value {
    json!({
        "currentVersion": env!("CARGO_PKG_VERSION"),
        "isExistingInstall": context.state.ran_before,
        "settings": context.state.settings.load(),
    })
}
