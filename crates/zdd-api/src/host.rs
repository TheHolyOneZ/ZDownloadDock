use std::io::{self, Read, Write};
use std::path::Path;

use serde_json::{Value, json};

use crate::client::{Client, ClientError};
use crate::protocol::Call;

pub const HOST_NAME: &str = "eu.zsync.zdownloaddock";
pub const CHROMIUM_IDS: [&str; 1] = ["jbfnbggcbnmhgccdcnjcpfmicajppjmd"];
pub const FIREFOX_ID: &str = "extension@zdownloaddock.zsync.eu";
const LONGEST_MESSAGE: u32 = 4 * 1024 * 1024;
const MOST_ANSWER: usize = 1024 * 1024 - 1024;

pub fn asked_by_a_browser(mut arguments: impl Iterator<Item = String>) -> bool {
    arguments.any(|argument| argument.starts_with("chrome-extension://") || argument == FIREFOX_ID)
}

fn read_message(from: &mut impl Read) -> io::Result<Option<Value>> {
    let mut length = [0u8; 4];
    match from.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_ne_bytes(length);
    if length > LONGEST_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the message of the browser is too long"));
    }
    let mut message = vec![0; length as usize];
    from.read_exact(&mut message)?;
    Ok(Some(serde_json::from_slice(&message)?))
}

fn write_message(into: &mut impl Write, message: &Value) -> io::Result<()> {
    let mut text = serde_json::to_vec(message)?;
    if text.len() > MOST_ANSWER {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        text = serde_json::to_vec(&json!({ "id": id, "problem": "The answer is too long." }))?;
    }
    let length = u32::try_from(text.len()).map_err(io::Error::other)?;
    into.write_all(&length.to_ne_bytes())?;
    into.write_all(&text)?;
    into.flush()
}

fn allowed(call: &Call) -> bool {
    matches!(
        call,
        Call::Hello { .. }
            | Call::Add { .. }
            | Call::TakeOver { .. }
            | Call::Begin { .. }
            | Call::Categories
            | Call::Show
    )
}

fn from_a_browser(call: Call) -> Call {
    if matches!(call, Call::Hello { .. }) { Call::Hello { browser: true } } else { call }
}

async fn reply(client: &mut Option<Client>, data: &Path, call: Call) -> Result<Value, ClientError> {
    let starts = !matches!(call, Call::Hello { .. });
    for last in [false, true] {
        if client.is_none() {
            *client = Some(if starts { Client::connect_or_start(data).await? } else { Client::connect(data).await? });
        }
        let Some(open) = client.as_mut() else { break };
        match open.ask::<Value>(call.clone()).await {
            Err(ClientError::Lost(error)) => {
                *client = None;
                if last {
                    return Err(ClientError::Lost(error));
                }
            }
            other => return other,
        }
    }
    Err(ClientError::NotRunning)
}

pub fn run(data: &Path) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let (mut input, mut output) = (io::stdin().lock(), io::stdout().lock());
    let mut client = None;
    while let Some(message) = read_message(&mut input)? {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let answer = match serde_json::from_value::<Call>(message).map(from_a_browser) {
            Ok(call) if allowed(&call) => match runtime.block_on(reply(&mut client, data, call)) {
                Ok(value) => json!({ "id": id, "value": value }),
                Err(error) => {
                    let running = !matches!(error, ClientError::NotRunning);
                    json!({ "id": id, "problem": error.to_string(), "running": running })
                }
            },
            Ok(_) => json!({ "id": id, "problem": "A browser may not ask for this." }),
            Err(error) => json!({ "id": id, "problem": format!("This was not understood: {error}") }),
        };
        write_message(&mut output, &answer)?;
    }
    Ok(())
}
