//! Calls the commands of the desktop app.
//!
//! The functions are looked up at run time, which needs no generated bindings
//! and so no unsafe code.

use js_sys::{Function, Object, Promise, Reflect};
use serde::de::DeserializeOwned;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Calls a command with named arguments.
pub async fn call<T: DeserializeOwned>(
    command: &str,
    arguments: &[(&str, JsValue)],
) -> Result<T, String> {
    let answer = send(command, arguments).await.map_err(|error| {
        error
            .as_string()
            .unwrap_or_else(|| format!("{command}: {error:?}"))
    })?;
    serde_wasm_bindgen::from_value(answer).map_err(|error| format!("{command}: {error}"))
}

async fn send(command: &str, arguments: &[(&str, JsValue)]) -> Result<JsValue, JsValue> {
    let tauri = Reflect::get(&js_sys::global(), &"__TAURI__".into())?;
    let core = Reflect::get(&tauri, &"core".into())?;
    let invoke: Function = Reflect::get(&core, &"invoke".into())?.dyn_into()?;
    let object = Object::new();
    for (name, value) in arguments {
        Reflect::set(&object, &(*name).into(), value)?;
    }
    let promise: Promise = invoke.call2(&core, &command.into(), &object)?.dyn_into()?;
    JsFuture::from(promise).await
}
