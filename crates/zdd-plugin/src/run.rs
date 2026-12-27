use std::panic::AssertUnwindSafe;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
use wasmi::{
    Caller, CompilationMode, Config, EnforcedLimits, Engine, Error, Extern, Instance, Linker, Memory, Module, Store,
    StoreLimits, StoreLimitsBuilder, TrapCode,
};

use crate::{PluginAbout, PluginError, PluginResult};

const LARGEST_FILE: usize = 8 * 1024 * 1024;
const LARGEST_REQUEST: usize = 64 * 1024;
const LARGEST_ANSWER: usize = 16 * 1024 * 1024;
const LARGEST_ABOUT: usize = 64 * 1024;
const LONGEST_WORDS: usize = 500;
const ABOUT_FUEL: u64 = 50_000_000;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub fuel: u64,
    pub memory: usize,
    pub requests: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self { fuel: 3_000_000_000, memory: 96 * 1024 * 1024, requests: 60 }
    }
}

pub trait Web: Send {
    fn get(&mut self, link: &Url, accept: Option<&str>) -> Result<(u16, Option<String>, Vec<u8>), String>;
    fn note(&mut self, words: &str);
}

struct Nothing;

impl Web for Nothing {
    fn get(&mut self, _: &Url, _: Option<&str>) -> Result<(u16, Option<String>, Vec<u8>), String> {
        Err("not now".into())
    }

    fn note(&mut self, _: &str) {}
}

struct Host<'a> {
    limits: StoreLimits,
    web: &'a mut dyn Web,
    about: Option<&'a PluginAbout>,
    answer: Vec<u8>,
    requests: u32,
}

#[derive(Deserialize)]
struct Request {
    link: String,
    #[serde(default)]
    accept: Option<String>,
}

#[derive(Serialize, Default)]
struct Answer {
    status: u16,
    link: String,
    body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn memory_of(caller: &Caller<'_, Host<'_>>) -> Result<Memory, Error> {
    let memory = caller.get_export("memory").and_then(Extern::into_memory);
    memory.ok_or_else(|| Error::new("the plugin has no memory"))
}

fn read(caller: &Caller<'_, Host<'_>>, at: u32, size: u32, most: usize) -> Result<Vec<u8>, Error> {
    let (at, size) = (at as usize, size as usize);
    if size > most {
        return Err(Error::new("the plugin sent too much at once"));
    }
    let memory = memory_of(caller)?;
    let part = at.checked_add(size).and_then(|end| memory.data(caller).get(at..end));
    part.map(<[u8]>::to_vec).ok_or_else(|| Error::new("the plugin pointed outside its memory"))
}

fn load(host: &mut Host<'_>, request: &[u8]) -> Result<Answer, String> {
    const MOST_REDIRECTS: usize = 5;
    let request: Request = serde_json::from_slice(request).map_err(|_| "the request is not written correctly")?;
    let about = host.about.ok_or("not now")?;
    let mut link = Url::parse(&request.link).map_err(|_| "this is not a link")?;
    for _ in 0..=MOST_REDIRECTS {
        if !about.may_reach(&link) {
            return Err(format!("{} is not allowed", link.host_str().unwrap_or("this address")));
        }
        host.requests = host.requests.checked_sub(1).ok_or("too many requests")?;
        let (status, next, body) = host.web.get(&link, request.accept.as_deref())?;
        match next.filter(|_| (300..400).contains(&status)) {
            Some(next) => link = link.join(&next).map_err(|_| "it leads to something that is not a link")?,
            None => {
                let body = String::from_utf8_lossy(&body).into_owned();
                return Ok(Answer { status, link: link.into(), body, error: None });
            }
        }
    }
    Err("it leads in circles".into())
}

fn http(mut caller: Caller<'_, Host<'_>>, at: u32, size: u32) -> Result<u32, Error> {
    let request = read(&caller, at, size, LARGEST_REQUEST)?;
    let host = caller.data_mut();
    let answer = load(host, &request).unwrap_or_else(|why| Answer { error: Some(why), ..Answer::default() });
    host.answer = serde_json::to_vec(&answer).map_err(|error| Error::new(error.to_string()))?;
    u32::try_from(host.answer.len()).map_err(|_| Error::new("the answer is too long"))
}

fn take(mut caller: Caller<'_, Host<'_>>, at: u32) -> Result<(), Error> {
    let answer = std::mem::take(&mut caller.data_mut().answer);
    let memory = memory_of(&caller)?;
    memory.write(&mut caller, at as usize, &answer).map_err(|_| Error::new("the plugin pointed outside its memory"))
}

fn note(mut caller: Caller<'_, Host<'_>>, at: u32, size: u32) -> Result<(), Error> {
    let words = read(&caller, at, size, LARGEST_REQUEST)?;
    let words: String = String::from_utf8_lossy(&words).chars().filter(|one| !one.is_control()).collect();
    caller.data_mut().web.note(&words.chars().take(LONGEST_WORDS).collect::<String>());
    Ok(())
}

fn told(error: &Error) -> PluginError {
    match error.as_trap_code() {
        Some(TrapCode::OutOfFuel) => PluginError::TooSlow,
        Some(TrapCode::GrowthOperationLimited) => PluginError::TooLarge,
        Some(TrapCode::UnreachableCodeReached) => PluginError::Broken("it gave up".into()),
        _ => PluginError::Broken(error.to_string().chars().take(200).collect()),
    }
}

struct Running<'a> {
    store: Store<Host<'a>>,
    instance: Instance,
    memory: Memory,
}

impl<'a> Running<'a> {
    fn start(wasm: &[u8], limits: Limits, web: &'a mut dyn Web, about: Option<&'a PluginAbout>) -> PluginResult<Self> {
        let no = |why: String| PluginError::NotAPlugin(why);
        if wasm.len() > LARGEST_FILE {
            return Err(no("it is larger than 8 MB".into()));
        }
        if !wasm.starts_with(b"\0asm") {
            return Err(no("it is not a WebAssembly file".into()));
        }
        let mut config = Config::default();
        config.consume_fuel(true).compilation_mode(CompilationMode::Lazy).enforced_limits(EnforcedLimits::strict());
        config.wasm_multi_memory(false).wasm_custom_page_sizes(false).ignore_custom_sections(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|error| no(error.to_string()))?;
        let guard = StoreLimitsBuilder::new().memory_size(limits.memory).memories(1).instances(1).tables(4);
        let host = Host {
            limits: guard.table_elements(100_000).trap_on_grow_failure(true).build(),
            web,
            about,
            answer: Vec::new(),
            requests: limits.requests,
        };
        let mut store = Store::new(&engine, host);
        store.limiter(|host| &mut host.limits);
        store.set_fuel(limits.fuel).map_err(|error| no(error.to_string()))?;
        let mut linker = <Linker<Host<'a>>>::new(&engine);
        let ready = linker
            .func_wrap("zdd", "http", http)
            .and_then(|linker| linker.func_wrap("zdd", "take", take))
            .and_then(|linker| linker.func_wrap("zdd", "note", note));
        ready.map_err(|error| no(error.to_string()))?;
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|error| if error.as_trap_code().is_some() { told(&error) } else { no(error.to_string()) })?;
        let memory = instance.get_memory(&store, "memory").ok_or_else(|| no("it shows no memory".into()))?;
        Ok(Self { store, instance, memory })
    }

    fn answer(&self, place: u64, most: usize) -> PluginResult<Vec<u8>> {
        let (at, size) = ((place >> 32) as usize, (place & 0xffff_ffff) as usize);
        if size > most {
            return Err(PluginError::TooLarge);
        }
        let part = at.checked_add(size).and_then(|end| self.memory.data(&self.store).get(at..end));
        part.map(<[u8]>::to_vec).ok_or(PluginError::Strange)
    }

    fn missing(name: &str) -> PluginError {
        PluginError::NotAPlugin(format!("it has no function {name}"))
    }
}

fn guarded<T>(work: impl FnOnce() -> PluginResult<T>) -> PluginResult<T> {
    std::panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(PluginError::Broken("it could not be run".into())))
}

pub fn about(wasm: &[u8]) -> PluginResult<PluginAbout> {
    guarded(|| {
        let mut nothing = Nothing;
        let limits = Limits { fuel: ABOUT_FUEL, requests: 0, ..Limits::default() };
        let mut plugin = Running::start(wasm, limits, &mut nothing, None)?;
        let tell = plugin.instance.get_typed_func::<(), u64>(&plugin.store, "zdd_about");
        let place = tell.map_err(|_| Running::missing("zdd_about"))?.call(&mut plugin.store, ());
        let text = plugin.answer(place.map_err(|error| told(&error))?, LARGEST_ABOUT)?;
        let about: PluginAbout =
            serde_json::from_slice(&text).map_err(|error| PluginError::Description(error.to_string()))?;
        about.checked()
    })
}

pub fn ask(
    wasm: &[u8],
    about: &PluginAbout,
    question: &Value,
    limits: Limits,
    web: &mut dyn Web,
) -> PluginResult<Value> {
    guarded(|| {
        let question = question.to_string();
        let size = u32::try_from(question.len()).map_err(|_| PluginError::TooLarge)?;
        let mut plugin = Running::start(wasm, limits, web, Some(about))?;
        let room = plugin.instance.get_typed_func::<u32, u32>(&plugin.store, "zdd_alloc");
        let room = room.map_err(|_| Running::missing("zdd_alloc"))?;
        let answer = plugin.instance.get_typed_func::<(u32, u32), u64>(&plugin.store, "zdd_ask");
        let answer = answer.map_err(|_| Running::missing("zdd_ask"))?;
        let at = room.call(&mut plugin.store, size).map_err(|error| told(&error))?;
        let memory = plugin.memory;
        memory.write(&mut plugin.store, at as usize, question.as_bytes()).map_err(|_| PluginError::Strange)?;
        let place = answer.call(&mut plugin.store, (at, size)).map_err(|error| told(&error))?;
        let text = plugin.answer(place, LARGEST_ANSWER)?;
        serde_json::from_slice(&text).map_err(|_| PluginError::Strange)
    })
}
