use super::{Caller, ROWS, Stopped};
use crate::{
    call::Kind,
    clock,
    identity::{Session, SessionKind},
    reference::{ConversationRef, Reference},
    wire::wait::{Arrival, Problem, Unread, Wait, Waited, WhatProblem},
};
use std::{
    io::{self, Write},
    time::Duration,
};

/// The exit code when nothing came.
const TIMED_OUT: u8 = 3;

/// The exit code when a Recipient cannot answer.
const RECIPIENT_PROBLEM: u8 = 4;

#[derive(clap::Args)]
pub(super) struct Args {
    /// c4.1, a Request you sent, or c4; none means any mail
    targets: Vec<String>,

    /// From 1s to 24h, such as 90s, 30m or 12h
    #[arg(long, value_name = "TIME", default_value = "100s", value_parser = Timeout::parse)]
    timeout: Timeout,
}

/// How long to wait, in the words of the caller.
#[derive(Clone)]
pub(super) struct Timeout {
    text: String,
    pub(super) time: Duration,
}

impl Timeout {
    pub(super) fn parse(text: &str) -> Result<Self, &'static str> {
        let (number, unit) = [("s", 1), ("m", 60), ("h", 60 * 60)]
            .into_iter()
            .find_map(|(unit, seconds)| Some((text.strip_suffix(unit)?, seconds)))
            .filter(|(number, _)| number.bytes().all(|byte| byte.is_ascii_digit()))
            .ok_or("use a number and s, m or h, such as 90s, 30m or 12h")?;
        let seconds = number
            .parse::<u64>()
            .ok()
            .and_then(|number| number.checked_mul(unit))
            .filter(|seconds| (1..=24 * 60 * 60).contains(seconds))
            .ok_or("it must be from 1s to 24h")?;
        Ok(Self {
            text: text.to_owned(),
            time: Duration::from_secs(seconds),
        })
    }
}

/// How long other commands suggest to wait for a Reply.
pub(super) const SUGGESTED: &str = "30m";

/// How an agent of this vendor runs a long wait. Claude Code is resumed when a command in the
/// background ends; Pi has no such thing, and no limit on one in the foreground. A token holder
/// may be either. Other commands suggest [`SUGGESTED`]; a timed-out wait repeats its own.
pub(super) fn long(vendor: SessionKind, targets: &str, timeout: &str) -> String {
    let targets = if targets.is_empty() {
        String::new()
    } else {
        format!(" {targets}")
    };
    let how = match vendor {
        SessionKind::Claude => "run in the background",
        SessionKind::Pi => "in the foreground",
        SessionKind::Token => "in the background if you can",
    };
    format!("forge-broker wait{targets} --timeout {timeout} ({how})")
}

pub(super) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let session = Session::unless_token(caller.env)?;
    let vendor = Session::kind(session.as_ref());
    let targets = args
        .targets
        .iter()
        .map(|target| Reference::parse(target))
        .collect::<Result<Vec<_>, _>>()?;
    let waited = caller.client()?.wait(
        Wait {
            session,
            targets,
            milliseconds: 0,
            participant: None,
        },
        args.timeout.time,
    )?;
    let out = &mut *caller.stdout;
    match waited {
        Waited::Arrived(arrivals) => print_arrivals(&arrivals, out)?,
        Waited::Problems(problems) => {
            print_problems(&problems, out)?;
            return Err(Stopped::Printed(RECIPIENT_PROBLEM));
        }
        Waited::TimedOut { problems, awaited } => {
            writeln!(
                out,
                "timeout: nothing after {}. Nothing is settled; it is safe to wait again.",
                args.timeout.text
            )?;
            for call in &awaited {
                writeln!(
                    out,
                    "{}: {} was last seen at {}.",
                    call.request,
                    call.recipient,
                    clock::local(call.last_seen)
                )?;
            }
            for problem in problems.iter().take(ROWS) {
                print_problem(problem, out)?;
            }
            if problems.len() > ROWS {
                writeln!(out, "and {} more", problems.len() - ROWS)?;
            }
            // Waiting again is for as long as the caller chose before.
            writeln!(
                out,
                "next: tell your user, or wait again: {}",
                long(vendor, &args.targets.join(" "), &args.timeout.text)
            )?;
            return Err(Stopped::Printed(TIMED_OUT));
        }
    }
    Ok(())
}

fn print_arrivals(arrivals: &[Arrival], out: &mut dyn Write) -> io::Result<()> {
    let mut reads = Vec::new();
    for arrival in arrivals.iter().take(ROWS) {
        match arrival {
            Arrival::Settled {
                request,
                reply,
                outcome,
            } => writeln!(
                out,
                "settled: {request} was answered by {reply} ({outcome}), already read"
            )?,
            Arrival::Unread(unread) => {
                print_unread(unread, out)?;
                let conversation = unread.message.conversation;
                if !reads.contains(&conversation) {
                    reads.push(conversation);
                }
            }
        }
    }
    if arrivals.len() > ROWS {
        writeln!(out, "and {} more", arrivals.len() - ROWS)?;
    }
    if !reads.is_empty() {
        print_reads(&reads, out)?;
    }
    Ok(())
}

/// Prints who sent a Message, where and of what kind.
pub(super) fn print_unread(unread: &Unread, out: &mut dyn Write) -> io::Result<()> {
    let Unread {
        message,
        kind,
        sender,
    } = unread;
    match kind {
        Kind::Reply { to, outcome } => writeln!(
            out,
            "reply: {message} from {sender} answers {to} ({outcome})"
        ),
        Kind::Request => writeln!(out, "mail: {message} from {sender} (Request)"),
        Kind::Message => writeln!(out, "mail: {message} from {sender}"),
    }
}

/// Prints how to read these Conversations, one after another.
pub(super) fn print_reads(
    conversations: &[ConversationRef],
    out: &mut dyn Write,
) -> io::Result<()> {
    let reads: Vec<String> = conversations
        .iter()
        .map(|conversation| format!("forge-broker read {conversation}"))
        .collect();
    writeln!(out, "next: {}", reads.join(", then "))
}

/// Prints each Request that cannot be answered, since each would end another wait.
fn print_problems(problems: &[Problem], out: &mut dyn Write) -> io::Result<()> {
    for problem in problems {
        print_problem(problem, out)?;
    }
    let requests: Vec<String> = problems
        .iter()
        .map(|problem| problem.request.to_string())
        .collect();
    writeln!(
        out,
        "next: tell your user. Waiting on {} again returns at once; leave {} out.",
        requests.join(" or "),
        if requests.len() == 1 { "it" } else { "them" }
    )
}

fn print_problem(problem: &Problem, out: &mut dyn Write) -> io::Result<()> {
    let Problem {
        request,
        recipient,
        what,
    } = problem;
    match what {
        WhatProblem::Retired { at } => write!(
            out,
            "recipient retired: {recipient} was Retired at {}.",
            clock::local(*at)
        )?,
        WhatProblem::NoSession {
            acts_as: Some(other),
        } => write!(
            out,
            "recipient has no session: {recipient}'s Session now acts as {other}."
        )?,
        WhatProblem::NoSession { acts_as: None } => write!(
            out,
            "recipient has no session: no Session acts as {recipient}."
        )?,
    }
    writeln!(out, " {request} has no Reply.")
}
