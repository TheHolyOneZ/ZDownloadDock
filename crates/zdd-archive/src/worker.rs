use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use zdd_core::{ArchiveProblem, ArchiveTrouble};

use crate::confine::confine;
use crate::stage::Report;
use crate::trouble;
use crate::unpack::{Job, unpack};

pub(crate) const ASKED: &str = "--unpack-archive";
pub(crate) const LONGEST_LINE: u64 = 4 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Word {
    Progress { done: u64, total: Option<u64>, file: String },
    Done(Report),
    Problem(ArchiveProblem),
}

pub fn serve_if_asked() -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    let asked = arguments.next().is_some_and(|argument| argument == ASKED) && arguments.next().is_none();
    asked.then(serve)
}

fn say(word: &Word) {
    let mut out = io::stdout().lock();
    let written = serde_json::to_writer(&mut out, word).map_err(io::Error::from);
    if written.and_then(|()| out.write_all(b"\n")).and_then(|()| out.flush()).is_err() {
        std::process::exit(3);
    }
}

fn serve() -> ExitCode {
    let mut line = String::new();
    if io::stdin().lock().take(LONGEST_LINE).read_line(&mut line).is_err() {
        return ExitCode::from(2);
    }
    let Ok(job) = serde_json::from_str::<Job>(&line) else {
        return ExitCode::from(2);
    };
    if let Err(error) = confine(&job.parts, &job.stage) {
        say(&Word::Problem(trouble(ArchiveTrouble::Internal, format!("The unpacker could not be secured: {error}"))));
        return ExitCode::FAILURE;
    }
    std::thread::spawn(|| {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        std::process::exit(3);
    });
    let result = unpack(&job, |done, total, file| say(&Word::Progress { done, total, file: file.to_owned() }));
    match result {
        Ok(report) => {
            say(&Word::Done(report));
            ExitCode::SUCCESS
        }
        Err(problem) => {
            say(&Word::Problem(problem));
            ExitCode::FAILURE
        }
    }
}
