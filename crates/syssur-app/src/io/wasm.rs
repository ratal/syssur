#[cfg(target_arch = "wasm32")]
use super::*;

#[cfg(target_arch = "wasm32")]
pub fn save_workspace_wasm(files: &BTreeMap<String, String>) -> String {
    if files.len() == 1 {
        if let Some((name, content)) = files.iter().next() {
            return export_single_file(name, content);
        }
    }
    export_all_files(files)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn export_single_file(name: &str, content: &str) -> String {
    export_text_ext(name, "sysml", content)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn export_text_ext(name: &str, _ext: &str, content: &str) -> String {
    match trigger_browser_download(name, content) {
        Ok(()) => format!("Downloaded {name}"),
        Err(err) => format!("Download error: {err}"),
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn export_binary_file(name: &str, _ext: &str, bytes: &[u8]) -> String {
    match trigger_browser_download_bytes(name, bytes) {
        Ok(()) => format!("Downloaded {name}"),
        Err(err) => format!("Download error: {err}"),
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn export_all_files(files: &BTreeMap<String, String>) -> String {
    let mut count = 0usize;
    for (name, content) in files {
        if trigger_browser_download(name, content).is_ok() {
            count += 1;
        }
    }
    format!("Triggered download for {count} .sysml file(s)")
}

#[cfg(target_arch = "wasm32")]
fn trigger_browser_download(filename: &str, content: &str) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(content));
    let opts = BlobPropertyBag::new();
    opts.set_type("text/plain;charset=utf-8");
    let blob =
        Blob::new_with_str_sequence_and_options(&parts, &opts).map_err(|e| format!("{e:?}"))?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|e| format!("{e:?}"))?;
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let a: HtmlAnchorElement = document
        .create_element("a")
        .map_err(|e| format!("{e:?}"))?
        .dyn_into()
        .map_err(|_| "not anchor")?;
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn trigger_browser_download_bytes(filename: &str, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&u8_arr.buffer());
    let opts = BlobPropertyBag::new();
    opts.set_type("application/octet-stream");
    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &opts)
        .map_err(|e| format!("{e:?}"))?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|e| format!("{e:?}"))?;
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let a: HtmlAnchorElement = document
        .create_element("a")
        .map_err(|e| format!("{e:?}"))?
        .dyn_into()
        .map_err(|_| "not anchor")?;
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn trigger_browser_file_upload_bytes(
    accept: &str,
    on_loaded: impl FnOnce(Result<(String, Vec<u8>), String>) + 'static,
) -> Result<(), String> {
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{FileReader, HtmlInputElement};

    let window = web_sys::window().ok_or("no browser window")?;
    let document = window.document().ok_or("no browser document")?;
    let input: HtmlInputElement = document
        .create_element("input")
        .map_err(|e| format!("{e:?}"))?
        .dyn_into()
        .map_err(|_| "not input element")?;
    input.set_type("file");
    input.set_accept(accept);

    let cb_cell = Rc::new(RefCell::new(Some(on_loaded)));
    let input_c = input.clone();
    let cb_cell_change = cb_cell.clone();

    let onchange = Closure::once(move |_ev: web_sys::Event| {
        let Some(files) = input_c.files() else {
            return;
        };
        let Some(file) = files.get(0) else {
            return;
        };
        let filename = file.name();
        let Ok(reader) = FileReader::new() else {
            if let Some(cb) = cb_cell_change.borrow_mut().take() {
                cb(Err("FileReader unavailable".to_string()));
            }
            return;
        };
        let reader_c = reader.clone();
        let cb_cell_load = cb_cell_change.clone();
        let onload = Closure::once(move |_ev: web_sys::Event| {
            let res = reader_c
                .result()
                .map(|val| js_sys::Uint8Array::new(&val).to_vec())
                .map(|bytes| (filename, bytes))
                .map_err(|e| format!("Failed reading uploaded file: {e:?}"));
            if let Some(cb) = cb_cell_load.borrow_mut().take() {
                cb(res);
            }
        });
        reader.set_onload(Some(onload.as_ref().unchecked_ref()));
        onload.forget();
        if let Err(err) = reader.read_as_array_buffer(&file) {
            if let Some(cb) = cb_cell_change.borrow_mut().take() {
                cb(Err(format!("read_as_array_buffer failed: {err:?}")));
            }
        }
    });

    input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
    onchange.forget();
    input.click();
    Ok(())
}
