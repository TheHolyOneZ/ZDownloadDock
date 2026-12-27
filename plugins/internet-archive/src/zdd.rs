use serde_json::{Value, json};

#[link(wasm_import_module = "zdd")]
unsafe extern "C" {
    fn http(at: *const u8, size: usize) -> usize;
    fn take(at: *mut u8);
    fn note(at: *const u8, size: usize);
}

#[unsafe(no_mangle)]
extern "C" fn zdd_alloc(size: usize) -> *mut u8 {
    Box::leak(vec![0; size].into_boxed_slice()).as_mut_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn zdd_about() -> u64 {
    give(&crate::about())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn zdd_ask(at: *const u8, size: usize) -> u64 {
    let question = unsafe { core::slice::from_raw_parts(at, size) };
    let question = serde_json::from_slice(question).unwrap_or(Value::Null);
    let answer = crate::ask(&question).unwrap_or_else(|why| json!({ "error": why }));
    give(&answer)
}

fn give(answer: &Value) -> u64 {
    let text: &'static mut [u8] = Box::leak(answer.to_string().into_bytes().into_boxed_slice());
    ((text.as_ptr() as u64) << 32) | text.len() as u64
}

pub fn get(link: &str) -> Result<Value, String> {
    let request = json!({ "link": link, "accept": "application/json" }).to_string();
    let answer = unsafe {
        let size = http(request.as_ptr(), request.len());
        let mut answer = vec![0; size];
        take(answer.as_mut_ptr());
        answer
    };
    let answer: Value = serde_json::from_slice(&answer).map_err(|error| error.to_string())?;
    if let Some(why) = answer["error"].as_str() {
        return Err(why.to_owned());
    }
    match answer["status"].as_u64() {
        Some(200) => serde_json::from_str(answer["body"].as_str().unwrap_or_default()).map_err(|error| error.to_string()),
        Some(status) => Err(format!("the server answered {status}")),
        None => Err("the server gave no answer".to_owned()),
    }
}

pub fn say(words: &str) {
    unsafe { note(words.as_ptr(), words.len()) }
}
