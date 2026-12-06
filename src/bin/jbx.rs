//! `jbx` — ONE BINARY, AND THE SPLIT THAT WAS NOT WORTH IT.
//!
//! Two of these existed for an afternoon: a hot half for what a harness
//! calls on every command, and a `jbxctl` for what a person types. The
//! reasoning was sound and the measurement did not support it — a Rust
//! binary does not build a parser at startup the way an interpreter
//! does, so carrying six more verbs costs nothing you can measure. See
//! the table in the README.
//!
//! What the split DID cost was real: two names to install, two to keep
//! in step, and a `jbxctl` that could not answer the hook it declared.

use std::io::Write;

use jobbox::{default_after, gain, hook, init, run, signals, slots, store, tail};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(dispatch(args));
}

fn dispatch(args: Vec<String>) -> i32 {
    let verb = args.first().map(String::as_str).unwrap_or("");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };

    match verb {
        "-v" | "-V" | "--version" => {
            jobbox::outln!("jbx {VERSION}");
            0
        }
        // ONE DOOR. `--help`, `help`, and `help <id>` are the same
        // verb: a reader who wants to know anything types one word, and
        // the pages behind it are named there rather than remembered.
        "" | "-h" | "--help" | "help" => with("help", rest, |how| {
            match how.free.first().filter(|a| looks_like_an_id(a)) {
                Some(id) => help_for(id, how),
                // PROSE IS STILL A VALUE, and the rule that every verb
                // declaring `--json` answers JSON has no exception to
                // remember — which is exactly what the test that caught
                // this exists for. `jbx describe` is the structured
                // form of the verb list; this is the page a person
                // reads, wrapped so a machine is never lied to.
                None => Answer(serde_json::json!({ "text": usage() }), 0)
                    .show(how, |v| print!("{}", v["text"].as_str().unwrap_or(""))),
            }
        }),
        "run" => match Flags::of("run", rest) {
            Ok(how) if how.after.is_some_and(|a| a > default_after()) && waiting_is_monitors(false) => refuse_cut(),
            Ok(how) => run::run(
                how.after.unwrap_or_else(default_after),
                &tail(rest),
                how.intent.as_deref(),
                how.no_input,
                how.agent.as_deref(),
            ),
            Err(code) => code,
        },
        // NOT IN THE HELP: it is one half of this binary talking to the
        // other, and a verb a person can be tempted to type by hand is a
        // verb that will be typed by hand.
        "supervise" => match rest.first() {
            Some(id) => {
                let after = rest
                    .iter()
                    .position(|a| a == "--after")
                    .and_then(|i| rest.get(i + 1))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(default_after);
                run::supervise(
                    id,
                    after,
                    rest.iter().any(|a| a == "--queued"),
                    rest.iter().any(|a| a == "--fg"),
                    &tail(&rest[1..]),
                    // BEFORE THE `--` ONLY: after it is the line, and a line
                    // that happens to say `--no-input` is not asking for it.
                    rest.iter().take_while(|a| a.as_str() != "--").any(|a| a == "--no-input"),
                    rest.iter()
                        .take_while(|a| a.as_str() != "--")
                        .position(|a| a == "--lane")
                        .and_then(|i| rest.get(i + 1))
                        .and_then(|v| jobbox::slots::Lane::parse(v).ok()),
                )
            }
            None => 2,
        },
        "hook" => {
            let binary = std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "jbx".into());
            // NAMED, OR CLAUDE. The name is what a settings file spells
            // out, so an unknown one is REFUSED LOUDLY rather than
            // treated as Claude: a hook that quietly speaks the wrong
            // dialect answers nothing and looks perfectly healthy, which
            // is the failure this whole table exists to avoid.
            // `--list` BELONGS ON THE VERB THAT CONSUMES THE TABLE, not
            // on a verb of its own: the question "which names does --cli
            // take" is asked from here, and `jbx clients` already means
            // something else entirely — whose endings are still unread.
            //
            // ITS BODY LIVES OUTSIDE THIS MATCH, and that is not taste: a
            // guard reads these arms to check that every verb answered is
            // a declared one, and it took the string literals of an
            // inlined body for verbs. A thin arm is what makes it legible.
            if asks_for_help(rest) {
                print!("{}", verb_usage("hook"));
                return 0;
            }
            if rest.iter().any(|a| a == "--list") {
                return with("hook", rest, list_dialects);
            }
            // THE CLIENT IS THE FIRST WORD THAT IS NOT A FLAG. `init`
            // writes `jbx hook claude --no-endings` onto `Stop`, and the
            // plugin a bare `jbx hook` — both have to reach a dialect.
            let endings = !rest.iter().any(|a| a == jobbox::init::NO_ENDINGS);
            let named = rest.iter().map(String::as_str).find(|a| !a.starts_with('-'));
            match dialect_named(named) {
                Some(d) => hook::hook(&binary, d, endings),
                None => 2,
            }
        }
        // THE INTENT COMES FIRST AND THE LINE AFTER `--`, so a name
        // with spaces is impossible to confuse with the command.
        // `--` IS NOT A NAME. Taken as one it queued a job called "--",
        // which is exactly the unnamed job this verb exists to refuse —
        // and the first test written for it found that.
        // `fg` TAKES EITHER, AND THE TWO CANNOT BE CONFUSED: an id is
        // `j` followed by seven hex digits and nothing else, which no
        // command is. A `--` settles it either way.
        // `fg` IS WAITING TOO, and was used as the way round the refusal
        // `wait` gives: a line declared up front never lets go, so the
        // agent sat in front of it exactly as `wait` would have made it.
        // Same rule, same place: where there is a Monitor to send the
        // waiting to, an agent's shell is refused both forms.
        "fg" => match Flags::of("fg", rest) {
            Err(code) => code,
            Ok(_) if waiting_is_monitors(false) => match rest.first() {
                Some(first) if looks_like_an_id(first) && rest.len() == 1 => refuse_wait(first),
                Some(_) => refuse_fg(&tail(rest)),
                None => usage_error("fg needs a line or a job id"),
            },
            Ok(how) => match rest.first() {
                Some(first) if looks_like_an_id(first) && rest.len() == 1 => {
                    note_grip(first, "brought back");
                    run::attach(first)
                }
                Some(_) => run::foreground(&tail(rest), how.intent.as_deref()),
                None => usage_error("fg needs a line or a job id"),
            },
        },
        "queue" if asks_for_help(rest) => {
            print!("{}", verb_usage("queue"));
            0
        }
        // THE FLAGS STOP AT `--`, so the intent is the first thing left
        // that is not one, and the line is everything past it. `--` is
        // never a free word here for the same reason.
        "queue" => match Flags::of("queue", rest) {
            Err(code) => code,
            Ok(how) => match how.free.first() {
                Some(intent) => run::queue(intent, &tail(rest), how.expect, how.lane.as_deref()),
                None => usage_error("queue needs an intent and a line: `jbx queue build -- make`"),
            },
        },
        "expect" => with("expect", rest, |how| {
            match (how.free.first(), how.free.get(1)) {
                (Some(id), Some(age)) => expect(id, age),
                _ => usage_error("expect wants a job and how long it should take: `jbx expect j1a2b3c4 4h`"),
            }
        }),
        "slots" => with("slots", rest, |f| slots_cmd(f.free.first().map(String::as_str), f)),
        "after" => with("after", rest, |f| match f.free.first() {
            Some(_) if waiting_is_monitors(false) => refuse_cut(),
            value => after_cmd(value.map(String::as_str), f),
        }),

        "describe" => with("describe", rest, |_| jobbox::describe::describe()),
        "how" => with("how", rest, how_to),
        "why" => with("why", rest, why),
        "bench" => with("bench", rest, |how| jobbox::bench::bench(
            how.free.first().and_then(|n| n.parse().ok()).unwrap_or(60),
            how.json,
        )),
        "health" => with("health", rest, health),
        "clients" => with("clients", rest, clients),
        "config" => with("config", rest, config),
        "signals" => with("signals", rest, |how| match how.free.first() {
            Some(audience) => signals::signals(audience, how.json, how.client.as_deref()),
            None => usage_error("signals needs an audience: agent or user"),
        }),
        "gain" => with("gain", rest, |how| if how.reset {
            gain_reset(how)
        } else { match gain::measure(
            how.free.first().map(String::as_str),
            // NOT GIVEN IS NOT `all`. A month, unless somebody asks for
            // more — `--since all` is how.
            how.since.unwrap_or(Some(gain::DEFAULT_WINDOW)),
        ) {
            Err(code) => code,
            Ok(v) => Answer(v, 0).show(how, |v| {
                gain::render(v, how.project_path, how.thresholds, table_width(how))
            }),
        } }),
        "init" => with("init", rest, |how| match dialect_named(how.cli.as_deref()) {
            Some(d) => init::init(how.undo, how.global_only, how.core, how.announce, d),
            None => 2,
        }),
        "watch" => with("watch", rest, |how| match waiting_is_monitors(false) {
            true => refuse_follow("Hand `jbx watch` to Monitor: one wake-up per job event, the endings included."),
            false => jobbox::watch::watch(how.all, how.json),
        }),
        "list" => with("list", rest, |how| listing(false, how)),
        "ps" => with("ps", rest, |how| listing(true, how)),
        "top" => with("top", rest, |how| match waiting_is_monitors(false) {
            true => refuse_follow("`jbx ps` says the same once; `top` redraws it for a person watching."),
            false => top(how),
        }),
        "prune" => with("prune", rest, prune),
        "status" => with("status", rest, |how| match how.free.first() {
            Some(id) => status(id, how),
            None => usage_error("status needs an id"),
        }),
        "tail" => with("tail", rest, |how| match how.free.first() {
            Some(id) if how.follow && waiting_is_monitors(false) => refuse_follow(&format!(
                "`jbx tail {id}` reads what it printed so far. To know when it ends, hand\n\
                 \x20 `jbx wait {id}` to Monitor — its wake-up carries the last lines."
            )),
            Some(id) => {
                note_grip(id, "read");
                tail_log(id, how.follow)
            }
            None => usage_error("tail needs an id"),
        }),
        "wait" => with("wait", rest, |how| {
            // WHAT IS WAITED FOR, said the way the refusal will repeat it.
            let what = match (how.free.first(), &how.file) {
                (Some(id), None) => id.clone(),
                (None, Some(path)) => format!("--file {path}"),
                (Some(_), Some(_)) => return usage_error("`jbx wait` takes a job or `--file`, not both"),
                (None, None) => return usage_error("wait needs an id, or `--file <path>`"),
            };
            // THE SAME REFUSAL FOR EVERY WAIT. A file or a pattern does not
            // change whose waiting this is: it is Monitor's (#5037).
            //
            // TWO WAYS TO KNOW IT IS AN AGENT'S SHELL. The hook marks a bare
            // `jbx wait` with `--via-agent`, but leaves any line with shell
            // punctuation alone — so `jbx wait x; jbx tail x` walked through,
            // and was seen to. The line itself now carries `JBX_AGENT_SHELL`
            // from its supervisor, whatever it is shaped like. Only where the
            // client has a Monitor to send the waiting to: elsewhere there is
            // nowhere better, and nothing is refused.
            // NOT A SUBAGENT'S (#5046): its turn ending ends it, so a
            // Monitor would wake nobody, and its waiting holds only itself.
            if waiting_is_monitors(how.via_agent) {
                let with_text = how.text.as_ref().map(|t| format!(" --text {t:?}")).unwrap_or_default();
                return refuse_wait(&format!("{what}{with_text}"));
            }
            // A DEADLINE BY DEFAULT WHEN WAITING ON A SIGN, never on a job.
            // A job ends; a line that never appears does not, and that is
            // how two waits outlived a compaction by two hours.
            let deadline = how.deadline.or(
                (how.file.is_some() || how.text.is_some()).then_some(WAIT_DEADLINE),
            );
            match &how.file {
                Some(path) => wait_file(path, how.text.as_deref(), deadline.unwrap_or(WAIT_DEADLINE)),
                None => wait(&what, how.text.as_deref(), deadline),
            }
        }),
        "kill" => with("kill", rest, |how| match (how.free.first(), how.older_than) {
            (Some(id), _) => {
                note_grip(id, "killed");
                kill(id, how.force)
            }
            (None, Some(age)) => kill_older_than(age, how.all, how.force),
            (None, None) if how.agent.is_some() => kill_agent(how.agent.as_deref().unwrap_or(""), how.force),
            (None, None) => usage_error("kill needs an id, `--too-old`, or `--agent <id>`"),
        }),
        // A FLAG IS NOT A VERB, and saying so is the difference between
        // "you spelled the verb wrong" and "that flag goes after one".
        // Somebody typing `jbx -x` was told they had invented a verb.
        other if other.starts_with('-') => {
            eprintln!("jbx: {other:?} is a flag, and jbx wants a verb first — `jbx <verb> {other}`");
            eprint!("{}", usage());
            2
        }
        other => {
            eprintln!("jbx: unknown verb {other:?}");
            // THE NEAREST VERB, NOT AN ALIAS. `ls` was reached for again
            // and again before `ps` (#5047); one name per verb keeps the
            // help short, and a hint costs nothing to those who never err.
            // BY MEANING BEFORE BY SPELLING. `jbx output <id>` is what an
            // agent typed to read a job (06/12/2026), and no keystroke
            // count leads from `output` to `tail`.
            if let Some(near) = verb_meant(other).or_else(|| nearest_verb(other)) {
                eprintln!("     did you mean `jbx {near}`?");
            }
            // ONE LINE, NOT THE WHOLE HELP. Forty lines of usage buried
            // the two that answered — and whoever piped this through
            // `tail` saw only the end of a list they had not asked for.
            eprintln!("     `jbx help` lists every verb.");
            2
        }
    }
}

/// A WORD FROM ANOTHER TOOL FOR A VERB WE HAVE. Still a hint and never an
/// alias: the verb keeps its one name, and the caller is told it.
fn verb_meant(word: &str) -> Option<&'static str> {
    match word {
        "output" | "log" | "logs" => Some("tail"),
        "jobs" => Some("ps"),
        "stop" | "cancel" => Some("kill"),
        _ => None,
    }
}

/// The verbs a person types, for the hint above.
const VERBS: &[&str] = &[
    "run", "fg", "queue", "expect", "slots", "after", "describe", "how", "why", "bench",
    "health", "clients", "config", "signals", "gain", "init", "watch", "list", "ps", "top",
    "prune", "status", "tail", "wait", "kill", "hook",
];

/// The verb one or two keystrokes away, if exactly one is closest.
fn nearest_verb(word: &str) -> Option<&'static str> {
    fn distance(a: &str, b: &str) -> usize {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let here = row[j + 1];
                row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(here + 1);
                prev = here;
            }
        }
        row[b.len()]
    }
    let mut scored: Vec<(usize, &str)> = VERBS.iter().map(|v| (distance(word, v), *v)).collect();
    scored.sort();
    match scored.as_slice() {
        [(d, v), rest @ ..] if *d <= 2 && *d < word.len() && rest.first().is_none_or(|(e, _)| e > d) => Some(v),
        _ => None,
    }
}

/// PARSE, THEN DO — and if the parsing failed, that IS the answer.
///
/// Every verb goes through here, so no verb can forget to refuse a flag
/// it does not take, and none has to remember to handle `--help`.
fn with(verb: &str, args: &[String], go: impl FnOnce(&Flags) -> i32) -> i32 {
    match Flags::of(verb, args) {
        Ok(how) => go(&how),
        Err(code) => code,
    }
}

fn usage() -> String {
    format!(
        "jbx {VERSION} — run a line, and detach it if it turns out to be long.\n\
         \n\
         \x20 jbx run -- '<line>'   run it, detaching after {:.0}s\n\
         \x20 jbx fg -- '<line>'    run it and NEVER let go — say so on purpose\n\
         \x20 jbx fg <id>           bring a detached job back to the foreground\n\
         \x20 jbx queue <intent> -- '<line>'\n\
         \x20                       hand it over before it starts, and name it\n\
         \x20 jbx hook [client]     answer an agent CLI — claude, gemini\n\
         \n\
         \x20 jbx ps [--all] [--full] [--json] [--width <n>]\n\
         \x20                       what is happening right now, here\n\
         \x20 jbx top [--all]       the same, redrawn, until you stop it\n\
         \x20 jbx prune [--all]     forget what is over, and what cannot be true\n\
         \x20 jbx list              … and what has finished, for a day\n\
         \x20 jbx watch             one line per job event, until nothing runs\n\
         \x20 jbx status <id>       state, exit code, where its log is\n\
         \x20 jbx tail <id> [-f]    what it printed\n\
         \x20 jbx wait <id>         block until it ends, exit with its code\n\
         \x20 jbx kill <id> | --too-old | --older-than <age>\n\
         \x20                       stop it, and everything it started\n\
         \x20 jbx slots [n|none]    how many queued jobs may run at once\n\
         \x20 jbx after [seconds]   how long a line may hold before detaching\n\
         \x20 jbx expect <id> <age> how long that job should take, so it is not\n\
         \x20                       called out for running for hours\n\
         \x20 jbx signals <who>     endings not yet read: agent or user\n\
         \x20 jbx gain [project]   what the wrapping bought, and cost\n\
         \x20 jbx bench [runs]      what the wrapping costs, per command\n\
         \x20 jbx health            what runs, what is mute, what is stranded\n\
         \x20 jbx clients           whose endings are still unread\n\
         \x20 jbx config            every setting, and where it came from\n\
         \x20 jbx help [id]         this, or what to do with one job\n\
         \x20 jbx how               the gestures: what to do, and when\n\
         \x20 jbx why               why it works this way\n\
         \x20 jbx describe          every verb and what it does, as JSON\n\
         \x20 jbx init [--undo] [--global-only] [--core|--announce]\n\
         \x20                       declare the wrapping hook, displacing rtk's\n\
         \n\
         JBX_AFTER   seconds before detaching (now {:.0})\n\
         JBX_DIR          where logs and records live (now {})\n\
         \n\
         A job that just detached: `jbx help <id>`. What to do, and when:\n\
         `jbx how`. Why it is built this way at all: `jbx why`.\n",
        default_after(),
        default_after(),
        jobbox::store::dir().display()
    )
}


fn usage_error(what: &str) -> i32 {
    eprintln!("jbx: {what}");
    eprint!("{}", usage());
    2
}

fn describe(state: &store::State) -> String {
    match state {
        // "QUEUED IS NOT STUCK." It is waiting its turn, and saying which
        // is the difference between someone leaving it alone and someone
        // going to look for a fault that is not there.
        store::State::Queued => "queued".into(),
        // TWO WORDS, BECAUSE THEY ARE TWO SITUATIONS. Still held, the
        // output is mirroring to whoever asked and the line may yet
        // finish in time and leave nothing behind; let go of, only the
        // log receives anything and only a verb will bring it back.
        store::State::Running { for_secs, detached: Some(true) } => {
            format!("background {for_secs:.0}s")
        }
        store::State::Running { for_secs, detached: Some(false) } => {
            format!("foreground {for_secs:.0}s")
        }
        // `held` NEVER REACHES HERE — the state alone cannot tell it, so
        // `held_or` below asks the record. Kept as a note because the
        // next person will look for it in this match first.
        // WRITTEN BEFORE THIS TOOL KNEW THE DIFFERENCE. The neutral word
        // is the honest one: saying "foreground" here would assert
        // something nobody observed, which is how a job that had been
        // let go of a quarter of an hour earlier came to read as held.
        store::State::Running { for_secs, detached: None } => {
            format!("running    {for_secs:.0}s")
        }
        store::State::Finished { code } => format!("finished  exit {code}"),
        store::State::Lost => "gone".into(),
    }
}

/// THE STATE, WITH WHAT ONLY THE RECORD KNOWS.
///
/// `describe` reads a state, and a state cannot say whether anybody ever
/// intended to let this job go. A line the harness is already running in
/// the background is held on purpose and reads as `foreground` — which
/// is true, and which somebody scanning a listing takes for "blocked for
/// thirty-five minutes".
fn held_or(r: &store::Record, state: &store::State) -> String {
    match state {
        store::State::Running { for_secs, detached: Some(false) } if r.held => {
            format!("held       {for_secs:.0}s")
        }
        // WHICH LINE IT STANDS IN, AND WHERE. A queued job in a lane is
        // waiting for the job ahead of it in that lane, not for a slot —
        // and "queued" alone sends the reader to `jbx slots`.
        store::State::Queued if r.lane.is_some() => lane_word(r),
        // ITS AGENT ENDED UNDER IT. Said in the state column, because
        // that is the column read when deciding what to stop.
        store::State::Running { for_secs, .. } if store::orphaned_at(&r.id).is_some() => {
            format!("orphaned   {for_secs:.0}s")
        }
        other => describe(other),
    }
}

/// `queued deliver 2/3`, or `queued deliver` once its turn has come
/// and it waits for a global slot instead.
fn lane_word(r: &store::Record) -> String {
    let name = r.lane.as_deref().unwrap_or("");
    match jobbox::slots::lane_position(name, r.pid) {
        Some((at, of)) => format!("queued     {name} {at}/{of}"),
        None => format!("queued     {name}"),
    }
}

/// `jbx list` — everything kept. `jbx ps` — only what is happening.
///
/// TWO VERBS BECAUSE THEY ANSWER TWO QUESTIONS. "What is going on right
/// now" is asked far more often than "what went on today", and a day of
/// finished jobs between you and the answer is a list you stop reading.
/// WHAT A VERB ANSWERED, BEFORE ANYBODY DECIDED HOW TO SHOW IT.
///
/// A verb builds a value; this decides whether it is printed as JSON or
/// rendered for a person — and the rendering reads THE SAME VALUE, so
/// the table and the JSON cannot say different things. Written by hand
/// side by side, they did: `--json` existed on three verbs out of twenty
/// because each one had to be remembered separately.
struct Answer(serde_json::Value, i32);

impl Answer {
    fn show(self, how: &Flags, human: impl FnOnce(&serde_json::Value)) -> i32 {
        if how.json {
            jobbox::outln!("{}", serde_json::to_string_pretty(&self.0).unwrap_or_default());
        } else {
            human(&self.0);
        }
        self.1
    }
}

/// A `&str` out of a value, because every reader below wants one and
/// `as_str().unwrap_or("")` twenty times reads like an accident.
fn text<'a>(v: &'a serde_json::Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// EVERY FLAG OF EVERY VERB, PARSED IN ONE PLACE.
///
/// What a verb accepts is declared in `describe::VERBS` — the same table
/// `jbx describe` publishes — so a flag cannot be accepted without being
/// documented, nor documented without being accepted.
///
/// AN UNKNOWN FLAG IS AN ERROR, NOT A NO-OP. `jbx list --help` printed a
/// table of jobs and said nothing about the flag; `jbx status --json`
/// was ignored in silence. Neither was a bug in a verb: both were a typo
/// that looked like it worked, which is the one failure this program
/// refuses everywhere else.
#[derive(Default)]
pub struct Flags {
    all: bool,
    full: bool,
    json: bool,
    undo: bool,
    global_only: bool,
    core: bool,
    announce: bool,
    list: bool,
    cli: Option<String>,
    follow: bool,
    /// `jbx gain --reset`: forget the readings instead of reading them.
    reset: bool,
    /// Seconds past which a still-running job is stopped by `prune`.
    older_than: Option<f64>,
    /// `jbx kill --force`: KILL at once, without asking with TERM first.
    force: bool,
    /// `jbx queue --expect 4h`: how long this one should take.
    expect: Option<f64>,
    /// `jbx queue --lane deliver[:1]`: the lane it waits its turn in.
    lane: Option<String>,
    /// `jbx wait --file <path>`: a file to wait for, instead of a job.
    file: Option<String>,
    /// `jbx wait --text <text>`: end as soon as this appears.
    text: Option<String>,
    /// `jbx wait --deadline 2h`: give up after this long.
    deadline: Option<f64>,
    /// `--agent <id>`: written by the hook on a subagent's line; on
    /// `list` and `kill`, the agent whose jobs are meant.
    agent: Option<String>,
    /// Written by the hook onto a `jbx wait` the AGENT typed, never onto
    /// one the harness backgrounds for it. See `allow_wait`.
    via_agent: bool,
    project_path: bool,
    thresholds: bool,
    /// `--since`: `None` when not given, `Some(None)` for `all`.
    since: Option<Option<f64>>,
    width: Option<usize>,
    client: Option<String>,
    after: Option<f64>,
    intent: Option<String>,
    /// Written by the hook onto every line it rewrites: the line gets no
    /// standard input. See `run::supervise`.
    no_input: bool,
    /// Positional arguments in order — an id, a project name, a number.
    free: Vec<String>,
}

impl Flags {
    fn of(verb: &str, args: &[String]) -> Result<Flags, i32> {
        let known = jobbox::describe::verb(verb).map(|v| v.flags).unwrap_or(&[]);
        let mut flags = Flags::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            // EVERYTHING AFTER A BARE `--` IS THE COMMAND LINE. It is
            // not ours to read, and reading it is how a wrapper starts
            // altering the thing it wraps.
            if arg == "--" {
                break;
            }
            if !arg.starts_with('-') {
                flags.free.push(arg.clone());
                continue;
            }
            let (flag, inline) = match arg.split_once('=') {
                Some((flag, value)) => (flag, Some(value.to_string())),
                None => (arg.as_str(), None),
            };
            if flag == "-h" || flag == "--help" {
                print!("{}", verb_usage(verb));
                return Err(0);
            }
            if !known.iter().any(|(name, _)| *name == flag) {
                eprintln!("jbx: `{flag}` is not a flag `jbx {verb}` takes");
                eprint!("{}", verb_usage(verb));
                return Err(2);
            }
            let mut value = || inline.clone().or_else(|| rest.next().cloned());
            match flag {
                "--all" => flags.all = true,
                "--full" => flags.full = true,
                "--json" => flags.json = true,
                "--via-agent" => flags.via_agent = true,
                "--reset" => flags.reset = true,
                // AN HOUR, SPELLED AS A WORD because that is the case
                // people arrive with: something has been sitting there
                // far too long and they want it gone.
                "--too-old" => flags.older_than = Some(3600.0),
                "--older-than" => match value().as_deref().map(str::trim).map(parse_age) {
                    Some(Some(secs)) => flags.older_than = Some(secs),
                    _ => return Err(usage_error(
                        "`--older-than` wants an age: 30s, 45m, 2h — a bare number means minutes",
                    )),
                },
                "--force" => flags.force = true,
                // READ BY THE HOOK ARM ITSELF, which never parses flags on
                // the hot path; accepted here so `--list` beside it is not
                // refused as a typo.
                "--no-endings" => {}
                "--expect" => match value().as_deref().map(str::trim).map(parse_age) {
                    Some(Some(secs)) => flags.expect = Some(secs),
                    _ => return Err(usage_error(
                        "`--expect` wants how long it should take: 30m, 4h — a bare number means minutes",
                    )),
                },
                "--file" => match value() {
                    Some(v) if !v.trim().is_empty() => flags.file = Some(v),
                    _ => return Err(usage_error("`--file` wants the path to wait for")),
                },
                "--text" => match value() {
                    Some(v) if !v.is_empty() => flags.text = Some(v),
                    _ => return Err(usage_error("`--text` wants the text to wait for")),
                },
                "--deadline" => match value().as_deref().map(str::trim).map(parse_age) {
                    Some(Some(secs)) => flags.deadline = Some(secs),
                    _ => return Err(usage_error("`--deadline` wants an age: 30m, 2h — a bare number means minutes")),
                },
                "--agent" => match value() {
                    Some(v) if !v.trim().is_empty() => flags.agent = Some(v.trim().to_string()),
                    _ => return Err(usage_error("`--agent` wants the agent's id, as `jbx ps` shows it")),
                },
                "--lane" => match value() {
                    Some(v) if !v.trim().is_empty() => flags.lane = Some(v),
                    _ => return Err(usage_error("`--lane` wants a name: `--lane deliver`, or `deliver:2`")),
                },
                "--undo" => flags.undo = true,
                "--global-only" => flags.global_only = true,
                "--core" => flags.core = true,
                "--announce" => flags.announce = true,
                "--list" => flags.list = true,
                "--cli" => match value() {
                    Some(name) => flags.cli = Some(name),
                    None => {
                        eprintln!("jbx: --cli names a client: {}",
                            jobbox::dialect::DIALECTS.iter().map(|d| d.name)
                                .collect::<Vec<_>>().join(", "));
                        return Err(2);
                    }
                },
                "--project-path" => flags.project_path = true,
                "--thresholds" => flags.thresholds = true,
                "--since" => match value().as_deref().map(jobbox::gain::window) {
                    Some(Some(span)) => flags.since = Some(span),
                    _ => {
                        return Err(usage_error(
                            "`--since` wants a span like `1h`, `24h`, `7d`, or `all`",
                        ))
                    }
                },
                "-f" => flags.follow = true,
                "--client" => flags.client = value(),
                "--intent" => flags.intent = value(),
                "--no-input" => flags.no_input = true,
                "--after" => match value().as_deref().map(str::trim).map(str::parse::<f64>) {
                    Some(Ok(n)) => flags.after = Some(n),
                    _ => return Err(usage_error("`--after` wants a number of seconds")),
                },
                "--width" => match value().as_deref().map(str::trim) {
                    Some("auto") => flags.width = None,
                    Some(n) => match n.parse::<usize>() {
                        Ok(n) => flags.width = Some(n.max(40)),
                        Err(_) => return Err(usage_error("`--width` wants columns, or `auto`")),
                    },
                    None => return Err(usage_error("`--width` wants columns, or `auto`")),
                },
                // UNREACHABLE BY CONSTRUCTION: the table said it exists.
                // If this ever fires, the table gained a flag nobody
                // taught the parser, and saying so beats ignoring it.
                other => {
                    eprintln!("jbx: `{other}` is declared but not implemented — please report it");
                    return Err(70);
                }
            }
        }
        Ok(flags)
    }
}

/// `-h` OR `--help`, BEFORE THE `--`, for the verbs that read their own
/// arguments instead of going through `Flags::of` — where every other verb
/// gets this for free. `hook` took it for a client's name and `queue` for
/// an intent with no line, and both answered with an error. After the `--`
/// it belongs to the command line, not to us.
fn asks_for_help(rest: &[String]) -> bool {
    rest.iter().take_while(|a| a.as_str() != "--").any(|a| a == "-h" || a == "--help")
}

/// What ONE verb takes, printed from the table that accepts it.
fn verb_usage(name: &str) -> String {
    let Some(v) = jobbox::describe::verb(name) else {
        return usage();
    };
    let mut text = format!("jbx {} — {}\n", v.name, v.summary);
    if v.flags.is_empty() {
        text.push_str("  takes no flags.\n");
    }
    for (flag, what) in v.flags {
        text.push_str(&format!("  {flag:<16} {what}\n"));
    }
    // AFTER THE FLAGS, because a flag is what you came for and a note is
    // what you did not know you needed.
    text.push_str(v.notes);
    text
}

/// How wide the table may draw itself.
///
/// The flag first, then the setting, then the terminal — and 100 when
/// nothing can say, which is the case that matters most: the usual
/// reader of `jbx ps` is an agent with no terminal at all.
fn table_width(how: &Flags) -> usize {
    if let Some(asked) = how.width {
        return asked;
    }
    if let (Some(set), _) = jobbox::config::width() {
        return set;
    }
    terminal_columns().unwrap_or(100)
}

/// THE TERMINAL IS ASKED, NOT GUESSED — and asked through a program
/// rather than through an `unsafe` call into libc, which is the same
/// call this project already declined to make for `/proc` on Windows.
///
/// `COLUMNS` is not consulted: a shell keeps it as its own variable and
/// does not export it, so reading it here answers for whoever last
/// exported one by hand — an old width, confidently wrong.
///
/// stdin is the controlling terminal and not the inherited one, so a
/// listing still measures right with something piped into it. No
/// terminal at all — a harness, `/dev/tty` returning ENXIO — is a `None`
/// and a fallback, never a guess.
fn terminal_columns() -> Option<usize> {
    use std::process::{Command, Stdio};
    let tty = std::fs::File::open("/dev/tty").ok()?;
    let out = Command::new("stty")
        .arg("size")
        .stdin(Stdio::from(tty))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).split_whitespace().nth(1)?.parse().ok()
}

/// AN AGE, WRITTEN THE WAY PEOPLE WRITE ONE.
///
/// A bare number means minutes, because that is the unit somebody has in
/// mind when they say a job has been there too long. Seconds and hours
/// are spelled out.
fn parse_age(text: &str) -> Option<f64> {
    let (number, scale) = match text.chars().last()? {
        's' => (&text[..text.len() - 1], 1.0),
        'm' => (&text[..text.len() - 1], 60.0),
        'h' => (&text[..text.len() - 1], 3600.0),
        // DAYS, BECAUSE THAT IS HOW SOMEBODY ASKS FOR A DAEMON. `jbx
        // expect <id> 3d` has to reach the ceiling and be told why it is
        // refused — spelling it as an unreadable age would answer with a
        // usage dump instead, which says nothing about services.
        'd' => (&text[..text.len() - 1], 86400.0),
        _ => (text, 60.0),
    };
    let n: f64 = number.trim().parse().ok()?;
    (n > 0.0).then_some(n * scale)
}

/// `jbx gain --reset [--all]` — SAY WHAT WAS FORGOTTEN, CHECKABLY.
///
/// A PROJECT NAMED ALONGSIDE IT IS REFUSED rather than ignored. `jbx gain
/// other --reset` reads as "reset `other`", and quietly resetting this
/// project instead is how somebody erases the history they meant to keep.
fn gain_reset(how: &Flags) -> i32 {
    if let Some(named) = how.free.first() {
        return usage_error(&format!(
            "`--reset` forgets this project, or every one with `--all` — not `{named}`. \
             Run it from that project's directory."
        ));
    }
    let (gone, kept, span) = gain::reset(how.all);
    if gone == 0 {
        jobbox::outln!("nothing to forget — no readings here.");
        return 0;
    }
    let day = |t: f64| {
        let secs = t as i64;
        let days = secs.div_euclid(86400);
        // Civil date from days since the epoch — no dependency for one line.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        format!("{d:02}/{m:02}")
    };
    let whose = if how.all { "every project".to_string() } else { jobbox::gain::project().0 };
    let when = span
        .map(|(a, b)| format!(" from {} to {}", day(a), day(b)))
        .unwrap_or_default();
    let readings = |n: usize| if n == 1 { "1 reading".to_string() } else { format!("{n} readings") };
    jobbox::outln!("forgot {} for {whose}{when}.", readings(gone));
    if kept > 0 {
        let were = if kept == 1 { "was" } else { "were" };
        jobbox::outln!("{}", jobbox::paint::dim(&format!(
            "{} from other projects {were} kept.", readings(kept)
        )));
    }
    0
}

/// `jbx prune` — FORGET WHAT IS OVER, AND WHAT CANNOT BE TRUE.
///
/// Two kinds of record deserve removing, and NOTHING ELSE DOES.
///
///   FINISHED — it has an exit code. `list` keeps a day of these on
///   purpose, and this is the way to say you have read them.
///
///   SICK — the record says a job is running and no process answers to
///   its pid. Nobody is waiting on it, nothing will ever write its code,
///   and it will sit in every listing looking like work in progress
///   until the six-hour sweep gets to it.
///
/// IT STOPS NOTHING. A job whose process is alive is left exactly where
/// it is, however old and however quiet — because age is not a fault and
/// silence is not either. The thirty-five-minute job that prompted this
/// verb was a harness's own background loop, held on purpose and mute by
/// design, and a prune that killed by age would have killed it first.
///
/// EACH REMOVAL IS NAMED AS IT HAPPENS. A destructive verb that prints a
/// count has told you nothing you can check.
fn prune(how: &Flags) -> i32 {
    let me = jobbox::gain::project().1;
    let mut finished = 0;
    let mut sick = 0;
    for r in store::all() {
        if !how.all && r.project != me {
            continue;
        }
        // SETTLED, because `Lost` is the answer a race produces out of
        // nothing — a supervisor between its last write and its exit is
        // momentarily neither running nor recorded. Removing a live
        // job's record on the strength of one glance is the one mistake
        // this verb must not make.
        let why = match store::settled_state(&r) {
            store::State::Finished { code } => Some(format!("finished {code}")),
            store::State::Lost => Some("gone — no process, and no exit code".into()),
            _ => None,
        };
        let Some(why) = why else { continue };
        if store::forget(&r.id) {
            if why.starts_with("finished") { finished += 1 } else { sick += 1 }
            // THE LINE ITSELF, TRIMMED — an id and a verdict tell you a
                // record went, not which one. Somebody scanning this wants
                // to recognise their own command.
                let line: String = r.command.chars().take(46).collect();
                jobbox::outln!("  {} {:<34} {}", r.id, why, jobbox::paint::dim(&line));
        }
    }
    if finished + sick == 0 {
        jobbox::outln!("nothing to forget — everything here is still happening.");
        return 0;
    }
    jobbox::outln!();
    jobbox::outln!("{}", jobbox::paint::dim(&format!(
        "{finished} finished, {sick} that could not be true. Anything still running was left alone."
    )));
    0
}

/// `jbx top` — `jbx ps`, REDRAWN, FOR SOMEBODY WATCHING.
///
/// The same table as `ps`, and deliberately the same code drawing it: a
/// second renderer would drift from the first, and the day it did the
/// live view would be the one nobody trusts.
///
/// IT DOES NOT TAKE THE ALTERNATE SCREEN, and that is a constraint
/// rather than a preference. Restoring it on Ctrl-C needs a signal
/// handler, this project carries no dependency for one, and a `top`
/// that leaves the alternate buffer up has broken the terminal of
/// whoever just wanted to look. Clearing the normal buffer costs a
/// leftover frame on exit — which is what `watch(1)` leaves too, and
/// nobody has ever minded.
///
/// WITHOUT A TERMINAL IT IS ONE SNAPSHOT. There is nothing to redraw
/// into, and a loop that never ends is how a pipe becomes a hang.
fn top(how: &Flags) -> i32 {
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() {
        return listing(true, how);
    }
    loop {
        // HOME, THEN ERASE WHAT IS BELOW — not a full clear, which
        // blanks the screen for one frame and reads as a flicker.
        print!("\x1b[H\x1b[J");
        let code = listing(true, how);
        if code != 0 {
            return code;
        }
        jobbox::outln!("\n\x1b[2mrefreshing every second — Ctrl-C to stop\x1b[0m");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

fn listing(only_alive: bool, how: &Flags) -> i32 {
    // SOMEBODY IS LOOKING, so this is when the drawer gets tidied. See
    // `signals::sweep` for why here and not in a hook, and why never in
    // `run`: those wrap every command on the machine.
    signals::sweep();
    let all = how.all;
    // THIS PROJECT BY DEFAULT. The store is machine-wide, and a list
    // holding four projects' work is a list where you cannot find your
    // own. The scope is the PROJECT and not the session: two Claude
    // Codes open on one directory are working on the same thing, and
    // scoping by session would blind each to half of it.
    let me = jobbox::gain::project().1;
    let alive = |r: &store::Record| {
        matches!(store::state_of(r), store::State::Queued | store::State::Running { .. })
    };
    let everything = store::all();
    let records: Vec<store::Record> = everything
        .iter()
        .filter(|r| (!only_alive || alive(r)) && (all || r.project == me))
        // ONE AGENT'S WORK, wherever it ran: an agent is not a project.
        .filter(|r| how.agent.is_none() || r.agent == how.agent)
        .cloned()
        .collect();
    // WHAT IS HIDDEN AND STILL RUNNING, counted. The tool this replaces
    // showed every session by default, and its reason was good: hiding
    // other people's work makes a full queue look empty, and somebody
    // spends ten minutes wondering why their own job never starts. The
    // default is yours now, so the count is what keeps that honest.
    let others = everything
        .iter()
        .filter(|r| r.project != me && alive(r))
        .count();
    // MACHINE-READABLE, AND EVERYTHING IN IT. A table drops what does not
    // fit a column; this drops nothing, which is the point of asking for
    // it. Empty stays an empty array rather than a sentence.
    if how.json {
        let rows: Vec<serde_json::Value> = records
            .iter()
            .map(|r| {
                serde_json::json!({
                    "id": r.id,
                    "state": describe(&store::state_of(r)).split_whitespace().next().unwrap_or(""),
                    // SAID AS ITS OWN FIELD rather than folded into the
                    // state word: a reader filtering on `state` should
                    // not have to learn a new value, and one that cares
                    // about deliberate holds can ask for this.
                    "held": r.held,
                    "detached": r.detached,
                    "queued": r.queued,
                    "mirror_cut": r.mirror_cut,
                    "pid": r.pid,
                    "intent": r.intent,
                    "command": r.command,
                    "project": r.project,
                    "client": r.client,
                    "cwd": r.cwd,
                    "started": r.started,
                    "log": store::log_path(&r.id).display().to_string(),
                    "silent_for": store::silence(r),
                })
            })
            .collect();
        jobbox::outln!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return 0;
    }
    if records.is_empty() {
        if only_alive {
            jobbox::outln!("nothing running here. `jbx list` shows what has finished.");
        } else {
            jobbox::outln!("nothing detached in this project.");
        }
        if others > 0 && !all {
            jobbox::outln!("{others} running in other projects — `--all` shows them.");
        }
        return 0;
    }
    // THE PROJECT COLUMN ONLY WHEN IT VARIES. Scoped, every row is the
    // same project and the column would be twelve characters of the
    // same word down the page; with `--all` it is the only thing that
    // says which work belongs to what.
    // WHAT IS LEFT, SHARED BETWEEN THE TWO COLUMNS THAT HOLD TEXT. The
    // others are as wide as what they hold and no wider; these two take
    // the room the terminal gives, because a full-screen window cutting
    // a line at 46 characters is the tool wasting what it was given.
    // THE CELLS ARE MEASURED BEFORE THE ROOM IS SHARED. These widths used
    // to be written down — 14 for the project, 16 for the state, 10 for
    // the mute mark — and `format!` never cuts a cell that runs past its
    // width: it pushes the rest of the row along. `held       12177s` is
    // 17, `finished  exit 127` is 18, and a project named past fourteen
    // letters added the rest, so a job held for three hours drew every
    // row one character past the terminal. Each state is read once, here,
    // so the row cannot say something other than what was measured.
    let rows: Vec<_> = records
        .iter()
        .map(|r| {
            let project = std::path::Path::new(&r.project)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "?".into());
            // MUTENESS IS ONLY SAID WHEN IT MATTERS. On every line it would
            // be a column people stop reading — and it is precisely the one
            // that must be seen the day it speaks.
            // AND NEVER ON A HELD JOB. The harness runs those in the
            // background itself and they print nothing for minutes at a
            // time by design — an `until` loop has nothing to say until it
            // is over. Calling that mute is raising an alarm about a
            // silence somebody chose.
            let mute = match store::silence(r) {
                Some(secs) if secs > store::mute_after() && !r.held => {
                    // NEVER A BYTE IS NOT GONE QUIET — see `store::wrote_nothing`.
                    let word = if store::wrote_nothing(r) { "NO OUTPUT" } else { "MUTE" };
                    format!("{word} {}s", secs as i64)
                }
                _ => String::new(),
            };
            (r, project, held_or(r, &store::state_of(r)), mute)
        })
        .collect();
    // THE STATE AND THE MUTE MARK GROW, AND ARE NEVER CUT: what they say is
    // what the row is for. A project name grows to 24 and is cut after
    // that, since a path's last word past that length is rarely the part
    // that tells two projects apart.
    let state_width = rows.iter().map(|(_, _, s, _)| s.chars().count()).max().unwrap_or(0).max(16);
    // THE MUTE MARK TAKES NO ROOM WHEN NOTHING IS MUTE, which is nearly
    // always: ten reserved blanks were ten columns the line never got.
    let mute_width = rows.iter().map(|(_, _, _, m)| m.chars().count()).max().unwrap_or(0);
    let width = table_width(how);
    let base = 10 + 1 + 5 + 1 + state_width + 1 + mute_width + 1;
    // AND THE PROJECT YIELDS FIRST IN A NARROW WINDOW. It keeps fourteen,
    // and gives up anything past that before the intent and the line fall
    // below the twenty they need to say anything — measured: at eighty
    // columns a 24-wide project pushed every row eleven characters over.
    let project_width = rows
        .iter()
        .map(|(_, p, _, _)| p.chars().count())
        .max()
        .unwrap_or(0)
        .clamp(14, 24)
        .min(width.saturating_sub(base + 1 + 20).max(14));
    let fixed = base + if all { project_width + 1 } else { 0 };
    let free = width.saturating_sub(fixed).max(20);
    // AND THE NAME COLUMN ONLY WHEN SOMEBODY NAMED SOMETHING. A derived
    // name is the first four words of the line printed beside the line —
    // thirty columns that repeat what is already there. It appears when
    // a caller actually said what the work was for, and then it is the
    // most useful thing on the row.
    // AND NOT IN A NARROW WINDOW EITHER: below about forty-five columns
    // of free space the two of them would each be too short to read, and
    // the line is the one that cannot be guessed from anything else.
    let name_width = if free >= 45 && records.iter().any(|r| !given_name(r).is_empty()) {
        (free * 2 / 5).clamp(20, 60)
    } else {
        0
    };
    let cell = |text: &str| -> String {
        if name_width == 0 {
            String::new()
        } else {
            format!("{:<name_width$} ", cut(text, name_width))
        }
    };
    // AND THE SPACE AFTER IT BELONGS TO IT. The cell prints
    // `<name><space>`, so leaving that space out of the share made the
    // row one character wider than the terminal — which is invisible
    // until a full-screen window wraps every line of the table.
    let wide = free - name_width - usize::from(name_width > 0);
    if all {
        jobbox::outln!(
            "{:<10} {:>5} {:<project_width$} {:<state_width$} {:<mute_width$} {}line",
            "id",
            "age",
            "project",
            "state",
            "",
            cell("intent")
        );
    } else {
        jobbox::outln!(
            "{:<10} {:>5} {:<state_width$} {:<mute_width$} {}line",
            "id", "age", "state", "", cell("intent")
        );
    }
    for (r, project, state, mute) in &rows {
        if all {
            jobbox::outln!(
                "{:<10} {:>5} {:<project_width$} {:<state_width$} {:<mute_width$} {}{}",
                r.id,
                age(r),
                cut(project, project_width),
                state,
                mute,
                cell(given_name(r)),
                shown_line(r, how, wide)
            );
        } else {
            jobbox::outln!(
                "{:<10} {:>5} {:<state_width$} {:<mute_width$} {}{}",
                r.id,
                age(r),
                state,
                mute,
                cell(given_name(r)),
                shown_line(r, how, wide)
            );
        }
    }
    if others > 0 && !all {
        jobbox::outln!("");
        jobbox::outln!("{others} more running in other projects — `--all` shows them.");
    }
    0
}

/// WHY AN ID IS UNKNOWN, ON STANDARD OUTPUT. A Monitor reads only
/// that stream: said on stderr, `jbx wait` on a vanished job woke it
/// with nothing at all, and a script's `sed` read an empty line (#5047).
fn unknown_job(id: &str) -> i32 {
    jobbox::outln!(
        "jbx: {id} is unknown — it ended in front of whoever ran it (such a line is never kept), \
         or it was collected a day after it ended. `jbx list` says what there is."
    );
    1
}

fn status(id: &str, how: &Flags) -> i32 {
    let Some(r) = store::read_record(id) else {
        return unknown_job(id);
    };
    // ASKED AFTER BY ID, so its front must not erase it on ending.
    store::mark_waited(id);
    // SETTLED, BECAUSE A SCRIPT ACTS ON THIS ANSWER. `ps` and `list` can
    // read `gone` for a job whose supervisor is between its last write
    // and its exit — the next refresh corrects them. A single-shot
    // answer has no next refresh.
    let state = store::settled_state(&r);
    // THE JOB'S CODE BECOMES OURS, so a script can decide without
    // reading a word of this.
    let code = match state {
        store::State::Finished { code: 0 } => 0,
        store::State::Finished { .. } => 1,
        _ => 0,
    };
    Answer(
        serde_json::json!({
            "id": r.id,
            "state": describe(&state),
            "queued": matches!(state, store::State::Queued),
            "lane": r.lane,
            "agent": r.agent,
            "orphaned_at": store::orphaned_at(&r.id),
            "lane_position": match (&state, &r.lane) {
                (store::State::Queued, Some(name)) => jobbox::slots::lane_position(name, r.pid)
                    .map(|(at, of)| serde_json::json!({ "at": at, "of": of })),
                _ => None,
            },
            "lost": matches!(state, store::State::Lost),
            "killed_at": store::killed_at(&r.id),
            "exit": match state { store::State::Finished { code } => Some(code), _ => None },
            "detached": r.detached,
            "pid": r.pid,
            "intent": r.intent,
            "line": r.command,
            "client": r.client,
            "cwd": r.cwd,
            "project": r.project,
            "started": r.started,
            "silent_for": store::silence(&r),
            "mirror_cut": r.mirror_cut,
            "log": store::log_path(&r.id).display().to_string(),
        }),
        code,
    )
    .show(how, |v| {
        jobbox::outln!("  id       {}", text(v, "id"));
        jobbox::outln!("  state    {}", text(v, "state"));
        if let Some(agent) = v["agent"].as_str() {
            match v["orphaned_at"].as_f64() {
                Some(at) => jobbox::outln!(
                    "  agent    {agent} — ended {} ago, and this outlived it; `jbx kill --agent {agent}`",
                    store::how_long(store::now() - at)
                ),
                None => jobbox::outln!("  agent    {agent}"),
            }
        }
        if let Some(lane) = v["lane"].as_str() {
            match (v["lane_position"]["at"].as_u64(), v["lane_position"]["of"].as_u64()) {
                (Some(at), Some(of)) => jobbox::outln!("  lane     {lane} — {at} of {of} in line"),
                _ => jobbox::outln!("  lane     {lane}"),
            }
        }
        if v["queued"] == true && v["lane"].is_null() {
            // "QUEUED IS NOT STUCK." It is waiting its turn, and saying
            // which is the difference between leaving it alone and going
            // to look for a fault that is not there.
            jobbox::outln!("           waiting for a slot — nothing is wrong; `jbx slots`");
            jobbox::outln!("           says how many may run at once.");
        }
        if v["lost"] == true && v["killed_at"].is_number() {
            // A DELIBERATE ACT, SAID AS ONE — rather than offered as one
            // of two guesses, when jbx is the one that did it.
            let ago = store::now() - v["killed_at"].as_f64().unwrap_or(0.0);
            jobbox::outln!("           stopped by `jbx kill` {} ago — no exit code,", store::how_long(ago));
            jobbox::outln!("           because the line never got to end on its own.");
        } else if v["lost"] == true {
            // THE EXPLANATION LIVES HERE, where somebody came to
            // understand one line rather than to scan forty.
            jobbox::outln!("           nothing recorded a code: it was stopped, or the");
            jobbox::outln!("           machine went down under it.");
        }
        jobbox::outln!("  line     {}", text(v, "line"));
        jobbox::outln!("  client   {}", text(v, "client"));
        jobbox::outln!("  where    {}", text(v, "cwd"));
        jobbox::outln!("  log      {}", text(v, "log"));
        if v["mirror_cut"] == true {
            // THE ONE PLACE THIS CAN BE SAID. Whoever piped the launcher
            // and closed it early had no channel left to be warned on —
            // and the truncated view they kept reads exactly like a
            // finished job.
            jobbox::outln!("  note     whoever was reading the launcher stopped early, so what");
            jobbox::outln!("           they saw was a truncated MIRROR. This log is the whole of it.");
        }
    })
}

fn tail_log(id: &str, follow: bool) -> i32 {
    use std::io::{Read, Seek, SeekFrom};
    let path = store::log_path(id);
    let Ok(mut file) = std::fs::File::open(&path) else {
        eprintln!("jbx: {id} has no log");
        return 1;
    };
    let mut text = String::new();
    let _ = file.read_to_string(&mut text);
    print!("{text}");
    let _ = std::io::stdout().flush();
    if !follow {
        return 0;
    }
    let mut at = file.stream_position().unwrap_or(0);
    loop {
        if let Some(r) = store::read_record(id) {
            let ended = matches!(
                store::state_of(&r),
                store::State::Finished { .. } | store::State::Lost
            );
            let _ = file.seek(SeekFrom::Start(at));
            let mut more = String::new();
            let _ = file.read_to_string(&mut more);
            at += more.len() as u64;
            print!("{more}");
            let _ = std::io::stdout().flush();
            if ended {
                return 0;
            }
        } else {
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
}

/// BLOCK UNTIL IT ENDS, and leave with its exit code.
///
/// THIS IS THE ANSWER TO "AND HOW DO I WAIT". A detached job that could
/// only be polled pushes every caller into writing the same sleep loop,
/// each one slightly wrong. The message printed at detachment names this
/// verb, so the thing it tells you to do has to exist.
/// THE DEADLINE A WAIT ON A SIGN GETS WHEN NOBODY NAMES ONE (#5037).
///
/// An hour, chosen on the ticket: 1.3 % of the hand-written wait loops
/// that ended on their own ran longer. A wait for a line that is never
/// going to be written has nothing else to end it.
const WAIT_DEADLINE: f64 = 3600.0;

/// WHAT HAS BEEN READ OF A FILE SO FAR, and whether a text has shown up.
///
/// Read from where it stopped, never from the top again: a log can be
/// gigabytes. The last few bytes are carried over, so a text that
/// straddles two reads is still found.
struct Watch {
    path: std::path::PathBuf,
    offset: u64,
    carry: Vec<u8>,
}

impl Watch {
    fn new(path: impl Into<std::path::PathBuf>) -> Watch {
        Watch { path: path.into(), offset: 0, carry: Vec::new() }
    }

    fn saw(&mut self, text: &str) -> bool {
        use std::io::{Read, Seek};
        let needle = text.as_bytes();
        let Ok(mut file) = std::fs::File::open(&self.path) else { return false };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        // TRUNCATED OR REPLACED: read it again from the start.
        if len < self.offset {
            self.offset = 0;
            self.carry.clear();
        }
        if file.seek(std::io::SeekFrom::Start(self.offset)).is_err() {
            return false;
        }
        let mut fresh = Vec::new();
        let _ = file.read_to_end(&mut fresh);
        self.offset += fresh.len() as u64;
        let mut seen = std::mem::take(&mut self.carry);
        seen.extend_from_slice(&fresh);
        let found = !needle.is_empty() && seen.windows(needle.len()).any(|w| w == needle);
        let keep = needle.len().saturating_sub(1).min(seen.len());
        self.carry = seen[seen.len() - keep..].to_vec();
        found
    }
}

/// `jbx wait --file <path> [--text <text>]` — WAIT FOR A SIGN, NOT A JOB.
///
/// The two shapes behind 72 % of the wait loops agents wrote by hand
/// (#5037): a file that appears, and a line that appears in one. Handed
/// to Monitor, it ends the moment the sign is there, and at the deadline
/// otherwise — exit 124, like `timeout`, saying what never came.
fn wait_file(path: &str, text: Option<&str>, deadline: f64) -> i32 {
    let began = store::now();
    let mut watch = Watch::new(path);
    loop {
        let there = match text {
            Some(t) => watch.saw(t),
            None => std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false),
        };
        if there {
            gain::record_wait(store::now() - began);
            match text {
                Some(t) => jobbox::outln!("jbx: {t:?} appeared in {path}"),
                None => jobbox::outln!("jbx: {path} is there"),
            }
            return 0;
        }
        if store::now() - began >= deadline {
            gain::record_wait(store::now() - began);
            let what = match text {
                Some(t) => format!("{t:?} never appeared in {path}"),
                None => format!("{path} never appeared"),
            };
            eprintln!(
                "jbx: {what} within {} — given up. Whatever was to write it may have \
                 stopped; `--deadline` waits longer.",
                store::how_long(deadline)
            );
            return 124;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// THE LAST LINES OF A FILE, read from its end — a log can be gigabytes.
fn last_lines(path: &std::path::Path, n: usize) -> Vec<String> {
    use std::io::{Read, Seek};
    let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let from = len.saturating_sub(64 * 1024);
    if file.seek(std::io::SeekFrom::Start(from)).is_err() {
        return Vec::new();
    }
    let mut tail = Vec::new();
    let _ = file.read_to_end(&mut tail);
    let text = String::from_utf8_lossy(&tail);
    let lines: Vec<&str> = text.trim_end_matches('\n').lines().collect();
    // A CUT FIRST LINE IS DROPPED: half a line reads as a different one.
    let skip = usize::from(from > 0 && lines.len() > n);
    lines[skip..].iter().rev().take(n).rev().map(|l| l.to_string()).collect()
}

/// WHAT A WAIT SAYS WHEN THE JOB HAS ENDED (#5034).
///
/// It used to say nothing and exit with the code, so every wait was
/// followed by a `tail` or a `status` to learn how it went — two calls
/// for one answer, and reads were 90 % of what agents did with a job.
/// Under Monitor each line printed here becomes the notification that
/// wakes the agent, so the answer arrives with the wake-up. Ten lines,
/// fixed: the exit code is what a script reads, `jbx tail` has the rest.
fn say_ending(r: &store::Record, code: Option<i32>) {
    let took = std::fs::metadata(store::code_path(&r.id))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() - r.started)
        .unwrap_or_else(|| store::now() - r.started);
    match code {
        Some(code) => jobbox::outln!("jbx: {} ({}) — exit {code} in {}", r.id, r.intent, store::how_long(took)),
        None => jobbox::outln!("jbx: {} ({}) — ended without leaving an exit code", r.id, r.intent),
    }
    for line in last_lines(&store::log_path(&r.id), 10) {
        jobbox::outln!("  {line}");
    }
}

fn wait(id: &str, text: Option<&str>, deadline: Option<f64>) -> i32 {
    let began = store::now();
    let mut watch = Watch::new(store::log_path(id));
    store::mark_waited(id);
    loop {
        let Some(r) = store::read_record(id) else {
            return unknown_job(id);
        };
        // A LINE IN ITS LOG, NOT ITS END: what `until grep -q … x.log`
        // was written for. Looked at before the state, so a job that
        // prints it and ends at once still counts as having printed it.
        if let Some(t) = text {
            if watch.saw(t) {
                gain::record_wait(store::now() - began);
                jobbox::outln!("jbx: {id} printed {t:?}");
                return 0;
            }
        }
        if let Some(limit) = deadline {
            if store::now() - began >= limit {
                gain::record_wait(store::now() - began);
                let what = text.map(|t| format!("{t:?} never appeared in its log")).unwrap_or_else(|| "it did not end".into());
                eprintln!("jbx: {id} — {what} within {} — given up; the job itself was left alone.",
                          store::how_long(limit));
                return 124;
            }
        }
        match store::settled_state(&r) {
            // ENDED WITHOUT THE SIGN: the wait is over, and it failed.
            store::State::Finished { .. } | store::State::Lost if text.is_some() => {
                // ONE LAST READ: it may have printed it on the way out.
                if text.is_some_and(|t| watch.saw(t)) {
                    gain::record_wait(store::now() - began);
                    jobbox::outln!("jbx: {id} printed {:?}", text.unwrap_or(""));
                    return 0;
                }
                gain::record_wait(store::now() - began);
                eprintln!("jbx: {id} ended without printing {:?}", text.unwrap_or(""));
                return 1;
            }
            // THE BLOCK IS WRITTEN DOWN BEFORE LEAVING, always. Time
            // handed back to a wait is time the wrapper did not save,
            // and a tool that forgot to subtract it would report its own
            // good intentions as a result.
            store::State::Finished { code } => {
                gain::record_wait(store::now() - began);
                // THE ENDING HAS NOW BEEN DELIVERED, so the message
                // announcing it has no recipient left. Waiting IS the
                // delivery: this call blocked until the job ended and is
                // about to exit with its code.
                //
                // IT MATTERS MOST WHERE NO HOOK REPORTS ENDINGS. The
                // announcing hooks used to empty this box every turn; an
                // install that declares only the wrapping hook has
                // nothing that does, so an unread ending would sit there
                // until the session died and then be listed by `jbx
                // health` as stranded, for ever, one box per session — an
                // alarm that always rings and is therefore never read.
                signals::forget(&store::client(), id);
                say_ending(&r, Some(code));
                return code;
            }
            store::State::Lost => {
                gain::record_wait(store::now() - began);
                // A JOB THAT LOST ITS EXIT CODE STILL ENDED, and this
                // call still carried that news. The box is cleared for
                // the same reason.
                signals::forget(&store::client(), id);
                say_ending(&r, None);
                return store::NO_ENDING;
            }
            store::State::Queued | store::State::Running { .. } => {
                std::thread::sleep(std::time::Duration::from_millis(200))
            }
        }
    }
}

/// Stop a detached line — and everything it started.
///
/// THE WHOLE GROUP GOES, not just the supervisor. A line is usually a
/// shell that started something else; killing the shell alone would
/// leave the real work running with nothing watching it.
/// `jbx kill --too-old` — STOP WHAT HAS BEEN GOING ON TOO LONG.
///
/// The id form asks about one job somebody has looked at. This one is
/// for the other situation: a listing full of things that should have
/// ended, and no wish to name them one at a time.
///
/// EACH ONE IS NAMED AS IT GOES. Stopping another session's work
/// silently is not a tidy-up, and a count tells you nothing you could
/// have checked. Held jobs are not spared: a harness's background loop
/// still waiting after an hour is exactly what somebody reaching for
/// this is looking at.
///
/// AND IT DOES NOT FORGET THEM. The record stays, so the log stays with
/// it — a job you have just stopped is the one whose output you are
/// most likely to want. `jbx prune` clears them afterwards.
fn kill_older_than(age: f64, all: bool, force: bool) -> i32 {
    let me = jobbox::gain::project().1;
    // NEVER THE HAND THAT IS DOING THIS. `jbx kill` is itself a wrapped
    // command, so its own wrapper has a record — and with a short age it
    // is old enough to match. Stopping it kills the kill, half way
    // through, and the caller sees a command that died for no reason it
    // can name.
    let mine = jobbox::store::ancestors();
    let mut stopped = 0;
    for r in store::all() {
        if !all && r.project != me {
            continue;
        }
        let ran_for = store::now() - r.started;
        if ran_for < age || !store::alive_and_ours(&r) || mine.contains(&r.pid) {
            continue;
        }
        note_grip(&r.id, "killed");
        jobbox::outln!("  {} running for {:.0}m — stopping it", r.id, ran_for / 60.0);
        kill(&r.id, force);
        stopped += 1;
    }
    if stopped == 0 {
        jobbox::outln!("nothing has been running that long.");
    } else {
        jobbox::outln!();
        jobbox::outln!("{}", jobbox::paint::dim(&format!(
            "{stopped} stopped. Their logs are still here — `jbx prune` clears the records."
        )));
    }
    0
}

/// `jbx kill --agent <id>` — STOP WHAT ONE SUBAGENT LEFT RUNNING.
///
/// The gesture #4907 was missing: a dozen waits under one session, and a
/// permission check that would not let them be stopped in bulk because
/// nothing proved they were not some live agent's work. The agent's id
/// is that proof, and this stops that agent's jobs and nobody else's.
/// Never ourselves or what runs us, for the same reason as `--too-old`.
fn kill_agent(agent: &str, force: bool) -> i32 {
    let mine = jobbox::store::ancestors();
    let mut stopped = 0;
    for r in store::all() {
        if r.agent.as_deref() != Some(agent) || !store::alive_and_ours(&r) || mine.contains(&r.pid) {
            continue;
        }
        note_grip(&r.id, "killed");
        jobbox::outln!("  {} {} — stopping it", r.id, r.intent);
        kill(&r.id, force);
        stopped += 1;
    }
    if stopped == 0 {
        jobbox::outln!("nothing of agent {agent} is running.");
    }
    0
}

fn kill(id: &str, force: bool) -> i32 {
    let Some(r) = store::read_record(id) else {
        jobbox::outln!("jbx: {id} is unknown");
        return 1;
    };
    // LOOKED AT BEFORE ANYTHING IS SIGNALLED. `stop` used to be the
    // first statement of this function, which made the record's pid an
    // instruction rather than a claim — and a record outlives the
    // process it names. One left behind by a reboot pointed at a
    // container shim the kernel had since given the number to; TERM and
    // then KILL would have gone to the shim, and `--force` would have
    // gone straight to the second. See `store::is_ours`.
    if !store::alive_and_ours(&r) {
        jobbox::outln!("jbx: {id} is not running — nothing was signalled");
        return 0;
    }
    if !force {
        stop(r.pid, "TERM");
        // ASKED, THEN CHECKED. `kill` reporting success does not mean
        // the process went — and on one CI runner the group form failed
        // while reporting nothing useful, leaving a job that read as
        // waiting for a slot it had been stopped from ever taking. What
        // is reported here is what was observed, not what was attempted.
        for _ in 0..20 {
            if !store::alive(r.pid) {
                // SAID OUT LOUD, because the code will not say it: a
                // killed line leaves an interrupt code a later reader
                // would take for a failure of the command itself.
                store::mark_killed(id);
                jobbox::outln!("jbx: {id} stopped");
                return 0;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // IT DID NOT GO. Ask harder rather than report a stop that did
        // not happen — and then check again, for the same reason.
    }
    stop(r.pid, "KILL");
    for _ in 0..20 {
        if !store::alive(r.pid) {
            let how = if force { "it was not asked first" } else { "it needed KILL" };
            store::mark_killed(id);
            jobbox::outln!("jbx: {id} stopped ({how})");
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    jobbox::outln!("jbx: {id} is still there (pid {}) — nothing this tool can do", r.pid);
    1
}

/// `jbx expect <id> <age>` — SAY HOW LONG IT SHOULD TAKE.
///
/// The escape hatch from the warning, and the only one: the alternative
/// is raising `warn_after` for everything, which puts the warning out
/// exactly where it works. It moves the line for ONE job and no further
/// — past the age it was given, that job is called out like any other.
///
/// AND IT IS CAPPED. Without a ceiling this verb is the off switch, and
/// asking for it is precisely what somebody running a daemon through jbx
/// would do. The ceiling is not a round number: a day is how long jbx
/// keeps a record at all.
fn expect(id: &str, age: &str) -> i32 {
    let Some(secs) = parse_age(age.trim()) else {
        return usage_error("expect wants how long it should take: 30s, 45m, 4h — a bare number means minutes");
    };
    if store::read_record(id).is_none() {
        jobbox::outln!("jbx: {id} is unknown");
        return 1;
    }
    if secs > store::LONGEST_EXPECTATION {
        jobbox::outln!(
            "jbx: {} is the most a job can be expected to take, and this asked for {}.",
            store::how_long(store::LONGEST_EXPECTATION),
            store::how_long(secs)
        );
        jobbox::outln!("     jbx keeps a job's record for a day and sweeps it after that, so a longer");
        jobbox::outln!("     expectation promises on something it does not keep. Anything meant to run");
        jobbox::outln!("     past that is a service — systemd, docker, something that starts it again");
        jobbox::outln!("     after a reboot. jbx runs a line; it does not keep one alive.");
        return 2;
    }
    if let Err(e) = store::write_expected(id, secs) {
        eprintln!("jbx: cannot write that down: {e}");
        return 2;
    }
    // THE OLD MARK GOES WITH IT. A job called out at two hours and then
    // given four would stay silent for half an hour and speak again on
    // the old cooldown — saying nothing about the four hours it was just
    // granted.
    let _ = std::fs::remove_file(store::warned_path(id));
    jobbox::outln!("jbx: {id} is expected to take {} — it is called out past that, not before.",
                   store::how_long(secs));
    0
}

/// Signal a job: the whole tree, then the supervisor itself.
///
/// BOTH, because neither is enough alone. The group carries everything
/// the line started, which is the point; but the group form is written
/// `-PID`, which some `kill` implementations read as an option, and one
/// runner refused it. Naming the process too costs one more call and
/// removes the dependency on that form working everywhere.
#[cfg(unix)]
fn stop(pid: u32, signal: &str) {
    let dash = format!("-{signal}");
    let group = format!("-{pid}");
    // `--` ENDS THE OPTIONS, so a negative pid cannot be read as one.
    let _ = std::process::Command::new("kill")
        .args([dash.as_str(), "--", group.as_str()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let _ = std::process::Command::new("kill")
        .args([dash.as_str(), "--", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(windows)]
fn stop(pid: u32, signal: &str) {
    // Windows has one hammer; `/T` takes the tree with it.
    let _ = signal;
    let _ = std::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// `jbx slots [n]` — READ THE CAP, OR SET IT.
///
/// It governs `queue` alone. A wrapped line is already running by the
/// time this tool sees it, so capping those would cap nothing — the
/// message says so rather than letting a number imply otherwise.
/// WHERE A SETTING GOES WHEN SOMEBODY SETS ONE.
///
/// THE PROJECT'S FILE WHEN THERE IS A PROJECT. Slots and the threshold
/// are the two things worth changing per repository — a deployment tree
/// wants a different cut from a crate that builds in four seconds — and
/// the project file is where the model already says such a thing lives.
///
/// ONLY WHERE A PROJECT ACTUALLY BEGINS, though. `project_root` falls
/// back to the working directory when it finds no marker, and a
/// `.jbx.yaml` dropped into whatever directory somebody was standing in
/// is litter, not configuration — the same rule `init` follows. Failing
/// a project, the global file, and the answer says which was written.
fn set_setting(key: &str, value: &str) -> i32 {
    let root = jobbox::config::project_root();
    let project = root.join(".claude").exists() || root.join(".git").exists();
    let file = if project { root.join(".jbx.yaml") } else { jobbox::config::path() };
    match jobbox::config::set_in(&file, key, value) {
        Ok(()) => {
            jobbox::outln!("  {key}: {value}");
            jobbox::outln!("  written to {}", file.display());
            if !project {
                jobbox::outln!("  (no project here, so this is the global file)");
            }
            0
        }
        Err(e) => {
            eprintln!("jbx: cannot write {}: {e}", file.display());
            1
        }
    }
}

/// `jbx after [seconds]` — READ IT, OR SET IT FOR THIS PROJECT.
fn after_cmd(value: Option<&str>, how: &Flags) -> i32 {
    if let Some(value) = value {
        match value.trim().parse::<f64>() {
            Ok(n) if n >= 0.0 => return set_setting("after", &format!("{n:.0}")),
            _ => {
                eprintln!("jbx: after takes a number of seconds");
                return 2;
            }
        }
    }
    let (secs, from) = jobbox::config::after();
    Answer(serde_json::json!({ "after": secs, "from": from.as_str() }), 0).show(how, |v| {
        jobbox::outln!("  {:.0}s before a long line detaches itself", v["after"].as_f64().unwrap_or(0.0));
        jobbox::outln!("  from {}", text(v, "from"));
        jobbox::outln!("  `jbx after <seconds>` sets it for this project.");
    })
}

fn slots_cmd(value: Option<&str>, how: &Flags) -> i32 {
    if let Some(value) = value {
        if value != "none" && value.parse::<usize>().is_err() {
            eprintln!("jbx: slots takes a number, or `none`");
            return 2;
        }
        return set_setting("slots", if value == "none" { "0" } else { value });
    }
    let (busy, cap) = slots::busy();
    Answer(serde_json::json!({ "busy": busy, "cap": cap }), 0).show(how, |v| {
        match v["cap"].as_u64() {
            Some(cap) => jobbox::outln!("  {} of {cap} slots busy", v["busy"]),
            None => jobbox::outln!("  {} running, no cap (`jbx slots <n>` sets one)", v["busy"]),
        }
        jobbox::outln!("  it holds back `jbx queue` only — a wrapped line is already running.");
    })
}

fn health(how: &Flags) -> i32 {
    // BEFORE COUNTING, TIDY — otherwise this verb reports a backlog it
    // was about to clear, which is how a list nobody can act on grows.
    signals::sweep();
    let records = store::all();
    let mut queued = 0;
    let mut running = 0;
    let mut finished = 0;
    let mut mute: Vec<(String, i64)> = Vec::new();
    let mut no_output: Vec<(String, i64, String)> = Vec::new();
    let mut endless: Vec<(String, i64, bool)> = Vec::new();
    for r in &records {
        match store::state_of(r) {
            store::State::Queued => queued += 1,
            store::State::Running { .. } => {
                running += 1;
                // NO COOLDOWN HERE. The pushed warning stops repeating
                // because nobody asked for it; this verb was asked, and
                // a state it hid for half an hour would be a state it
                // got wrong.
                let ran_for = store::now() - r.started;
                if store::nobody_is_watching(r) && ran_for >= store::allowed_to_run_record(r) {
                    endless.push((r.id.clone(), ran_for as i64, store::expected_of(&r.id).is_some()));
                }
                if let Some(secs) = store::silence(r) {
                    if secs > store::mute_after() {
                        if store::wrote_nothing(r) {
                            no_output.push((r.id.clone(), secs as i64, line_end(&r.command)));
                        } else {
                            mute.push((r.id.clone(), secs as i64));
                        }
                    }
                }
            }
            _ => finished += 1,
        }
    }
    let (busy, cap) = jobbox::slots::busy();
    let stranded = jobbox::signals::stranded(&store::client());
    let code = if mute.is_empty() && no_output.is_empty() && stranded.is_empty() && endless.is_empty()
    { 0 } else { 1 };
    Answer(
        serde_json::json!({
            "running": running,
            "queued": queued,
            "finished": finished,
            "slots_busy": busy,
            "slots_cap": cap,
            "mute": mute.iter().map(|(id, secs)| serde_json::json!({
                "id": id, "silent_for": secs,
            })).collect::<Vec<_>>(),
            "no_output": no_output.iter().map(|(id, secs, end)| serde_json::json!({
                "id": id, "silent_for": secs, "line_end": end,
            })).collect::<Vec<_>>(),
            "long_running": endless.iter().map(|(id, secs, said)| serde_json::json!({
                "id": id, "running_for": secs, "expected": said,
            })).collect::<Vec<_>>(),
            "stranded": stranded.iter().map(|(who, held)| serde_json::json!({
                "client": who, "waiting": held,
            })).collect::<Vec<_>>(),
        }),
        code,
    )
    .show(how, |v| {
        jobbox::outln!(
            "  {} running · {} queued · {} finished and kept",
            v["running"], v["queued"], v["finished"]
        );
        match v["slots_cap"].as_u64() {
            Some(cap) => jobbox::outln!(
                "  {} of {cap} slots busy — `jbx queue` waits when they are full", v["slots_busy"]
            ),
            None => jobbox::outln!("  {} slots held, no cap", v["slots_busy"]),
        }
        let mute = v["mute"].as_array().map(Vec::as_slice).unwrap_or_default();
        let no_output = v["no_output"].as_array().map(Vec::as_slice).unwrap_or_default();
        if mute.is_empty() && no_output.is_empty() {
            jobbox::outln!("  nothing is mute.");
        }
        if !no_output.is_empty() {
            // NEVER A BYTE, SAID APART FROM GONE QUIET, because the two ask
            // for different gestures. The end of each line is shown AS
            // WRITTEN, not read for meaning — jbx guesses nothing about what
            // a command will do — so the reader can see a `| tail` for
            // themselves, and the likely causes are named once below.
            jobbox::outln!("  NO OUTPUT — running, and nothing ever written to their log:");
            for m in no_output {
                jobbox::outln!("    {}  for {}s   {}", text(m, "id"), m["silent_for"], text(m, "line_end"));
            }
            jobbox::outln!("    a filter that prints only at the end (`| tail`, `| sort`), or output kept");
            jobbox::outln!("    in a buffer (`stdbuf -oL`, `PYTHONUNBUFFERED=1`), keeps a log empty while the work goes on.");
        }
        if !mute.is_empty() {
            // NAMED, NOT COUNTED. A number here would send somebody to
            // `list` to find out which one, and the point is to answer
            // that now.
            jobbox::outln!("  MUTE — running, but nothing written to their log for a while:");
            for m in mute {
                let id = text(m, "id");
                jobbox::outln!("    {id}  silent {}s   jbx tail {id}", m["silent_for"]);
            }
        }
        let endless = v["long_running"].as_array().map(Vec::as_slice).unwrap_or_default();
        if !endless.is_empty() {
            // WHAT JBX IS NOT, said where somebody is already looking at
            // what it holds. The same sentence goes out on the hook; here
            // it is asked for, so it is shorter.
            jobbox::outln!("  RUNNING FOR HOURS — nobody is holding these, and jbx is not keeping them alive:");
            for e in endless {
                let id = text(e, "id");
                let said = if e["expected"].as_bool() == Some(true) { "  (past what it was expected to take)" } else { "" };
                jobbox::outln!("    {id}  running {}{said}",
                               store::how_long(e["running_for"].as_f64().unwrap_or(0.0)));
            }
            jobbox::outln!("    a reboot ends them, records and all. Something with no end of its own is a");
            jobbox::outln!("    service: systemd, docker. One long piece of work? `jbx expect <id> 4h`.");
            // AND WHETHER ANY AGENT WILL HEAR IT. Listed here is not told
            // there: the agent that left these is only held to them when
            // a turn ends, and only if that hook is declared somewhere.
            let told = jobbox::dialect::DIALECTS
                .iter()
                .any(|d| jobbox::init::declares_turn_end(d) == Some(true));
            if !told {
                jobbox::outln!("    no agent is told about these: no client declares the hook that ends a turn — `jbx init`.");
            }
        }
        let stranded = v["stranded"].as_array().map(Vec::as_slice).unwrap_or_default();
        if !stranded.is_empty() {
            jobbox::outln!("  endings addressed to sessions that are gone — nobody will read these:");
            for s in stranded {
                let who = text(s, "client");
                jobbox::outln!("    {who}  {} waiting   jbx signals agent --client {who}", s["waiting"]);
            }
        }
    })
}

/// THE LAST WORDS OF A LINE, AS WRITTEN — what `health` shows beside a job
/// that has printed nothing, so a `| tail` at its end can be seen rather
/// than guessed at.
fn line_end(command: &str) -> String {
    let flat = command.replace('\n', " ");
    let n = flat.chars().count();
    if n <= 40 {
        flat
    } else {
        format!("…{}", flat.chars().skip(n - 39).collect::<String>())
    }
}

fn clients(how: &Flags) -> i32 {
    let me = store::client();
    let all = jobbox::signals::all_clients();
    Answer(
        serde_json::json!({
            "me": me,
            "clients": all.iter().map(|(who, held)| serde_json::json!({
                "client": who, "waiting": held, "is_this_session": *who == me,
            })).collect::<Vec<_>>(),
            // THE PERSON'S BOX IS SHARED ON PURPOSE — one human wants
            // every ending, whichever session started it — so it is one
            // field, not a column repeated down the table.
            "person_waiting": jobbox::signals::held_for_the_person(),
        }),
        0,
    )
    .show(how, |v| {
        let rows = v["clients"].as_array().map(Vec::as_slice).unwrap_or_default();
        if rows.is_empty() {
            jobbox::outln!("  no mailbox yet — nothing has finished in the background.");
            return;
        }
        jobbox::outln!("  {:<28} {:<8} {}", "client", "waiting", "");
        for row in rows {
            let mark = if row["is_this_session"] == true { "  ← this session" } else { "" };
            jobbox::outln!("  {:<28} {:<8}{mark}", text(row, "client"), row["waiting"]);
        }
        jobbox::outln!("  {:<28} {:<8}  ← the person, shared by every session",
                 "(you)", v["person_waiting"]);
    })
}

/// WHETHER STANDING IN FRONT OF A JOB IS REFUSED HERE — for `wait` and
/// `fg` alike, since both are the same waiting under two names.
///
/// Only an agent's shell (the hook marked the line, or its supervisor
/// exported JBX_AGENT_SHELL), only under a client with a Monitor to send
/// the waiting to, and never a subagent's (#5046): its turn ending ends
/// it, so a Monitor would wake nobody and its waiting holds only itself.
fn waiting_is_monitors(via_agent: bool) -> bool {
    // THE VERDICT IS CARRIED, NOT REDONE. The hook marks a line, and the
    // supervisor exports JBX_AGENT_SHELL, only once each has found waiting
    // refused — with the person's environment. Asking `allow_wait` again
    // here read the LINE's environment, and `JBX_ALLOW_WAIT=1 jbx fg`
    // granted itself the exception.
    // `--via-agent` STANDS ON ITS OWN: the hook writes it only for a
    // client with a Monitor and never for a subagent, so it needs neither
    // asked again — and asking needed the client's environment, which
    // the line does not always have.
    let subagent = std::env::var("JBX_AGENT").is_ok_and(|a| !a.trim().is_empty());
    via_agent
        || (std::env::var_os(jobbox::run::AGENT_SHELL).is_some()
            && !subagent
            && jobbox::harness::here().and_then(|h| h.backgrounder).is_some())
}

/// FOLLOWING IS WAITING. `watch`, `top` and `tail -f` run until stopped —
/// or until nothing runs — and an agent sitting on one stands still as
/// surely as on `jbx wait`. What it wanted is a wake-up: Monitor's.
fn refuse_follow(gesture: &str) -> i32 {
    refuse(&format!(
        "jbx: nothing ran. Following is waiting, and waiting is Monitor's job here.\n\
         \x20 {gesture}"
    ))
}

/// SAY A REFUSAL WHERE IT WILL BE READ, and answer 2.
///
/// On standard error, like any refusal — AND IN THE LINE'S OWN LOG WHEN
/// THAT WAS SILENCED. Seen twice in one session on 06/12/2026: `jbx wait
/// <id> >/dev/null 2>&1; jbx status <id>` — the refusal went to the null
/// device, the line carried on, and the agent read "background 53s" as
/// proof that `wait` does not block. It then stacked three hand-made
/// watchers on a Monitor it had already armed. A refusal nobody reads
/// refuses nothing: it only makes the tool look broken.
///
/// THROUGH THE LINE'S NOTE, NOT ITS LOG. The line writes its log at its
/// own position, so a paragraph appended while it runs is written over
/// by the next thing it prints — the first version of this did exactly
/// that, and its test lost the `echo` that followed. The note is poured
/// into the log when the line ends, which is where a `jbx run` inside a
/// line already says it stepped aside. ONLY WHEN SILENCED: said twice
/// otherwise.
fn refuse(said: &str) -> i32 {
    eprintln!("{said}");
    if stderr_is_null() {
        if let Some(outer) = std::env::var("JBX_WRAPPED").ok().filter(|id| looks_like_an_id(id)) {
            use std::io::Write;
            let note = std::fs::OpenOptions::new().create(true).append(true).open(store::note_path(&outer));
            if let Ok(mut note) = note {
                let _ = writeln!(
                    note,
                    "\n{said}\n\
                     \x20 (this line sent that refusal to the null device — it is said here so\n\
                     \x20 that it is read: the command it answers did NOT do what it was asked.)"
                );
            }
        }
    }
    2
}

/// Whether our standard error is the null device — `2>/dev/null`, or a
/// `2>&1` behind a `>/dev/null`. Asked of the device and not of a name,
/// since a descriptor has no name to compare.
#[cfg(unix)]
fn stderr_is_null() -> bool {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    match (std::fs::metadata("/dev/stderr"), std::fs::metadata("/dev/null")) {
        (Ok(ours), Ok(null)) => ours.file_type().is_char_device() && ours.rdev() == null.rdev(),
        _ => false,
    }
}

/// NOT ASKED ON WINDOWS, where nothing has been watched: no refusal is
/// repeated there, which is what happened everywhere before.
#[cfg(not(unix))]
fn stderr_is_null() -> bool {
    false
}

/// THE CUT IS THE PERSON'S. An agent lengthening it — for one line with
/// `--after`, for the project with `jbx after` — is an agent choosing to
/// stand still for longer, which is the choice this tool takes away.
fn refuse_cut() -> i32 {
    refuse(
        "jbx: nothing changed. How long a line may hold you is not yours to set.\n\
         \x20 Run the line plainly: long, it detaches and names the `jbx wait` to hand\n\
         \x20 Monitor — whose wake-up carries the result."
    )
}

/// `fg` REFUSED, AND THE LINE HANDED BACK. Nothing is lost by running it
/// plainly: a quick line comes back as though jbx were not there, and a
/// long one detaches with the Monitor gesture in hand — whose wake-up
/// carries the result `fg` was asked for. Same rule as `refuse_wait`: the
/// setting is not named.
fn refuse_fg(line: &str) -> i32 {
    refuse(&format!(
        "jbx: nothing ran. Standing in front of a line is Monitor's job here, not yours.\n\
         \x20 Run the line as it is: {line}\n\
         \x20 Quick, it comes back as though jbx were not there. Long, it detaches and\n\
         \x20 names the `jbx wait` to hand Monitor — whose wake-up carries the result."
    ))
}

/// SAY WHAT TO DO INSTEAD, and DO NOT NAME THE SETTING.
///
/// A refusal that only refuses sends the caller looking for another way
/// to stand still, and there is always one — a `sleep` in a loop, a
/// `tail -f`, a poll every second. So this names the gesture that was
/// wanted.
///
/// It does NOT name `allow_wait`. Telling an agent which setting forbade
/// this is telling it where to go and switch the guardrail off, and a
/// resourceful one will: the config file is a file, and editing files is
/// what it does all day. The person who set it already knows it exists —
/// `jbx config` says so, to whoever asks.
fn refuse_wait(id: &str) -> i32 {
    // AND HOW TO GET HOLD OF MONITOR, here above all: whoever reads this
    // has just used Bash because it was the tool within reach. See
    // `Harness::summon`.
    let reach = jobbox::harness::here()
        .map(jobbox::harness::how_to_reach)
        .filter(|r| !r.is_empty())
        .map(|r| format!("\x20 {r}\n"))
        .unwrap_or_default();
    refuse(&format!(
        "jbx: this waiting is Monitor's, not yours.\n\
         \x20 Hand `jbx wait {id}` to Monitor — it ends when the job does, and that\n\
         \x20 ending wakes you. Then carry on with this turn.\n\
         {reach}\
         \x20 jbx help {id}    everything else you can do with it"
    ))
}

fn config(how: &Flags) -> i32 {
    use jobbox::config;

    let (after, after_from) = config::after();
    let (mute, mute_from) = config::mute_after();
    let (slots, slots_from) = config::slots(jobbox::slots::default_cap());
    let (dir, dir_from) = config::dir(store::root());
    let (compose, compose_from) = config::compose();
    let (on, on_from) = config::enabled();
    let (waiting, waiting_from) = config::allow_wait();
    let (width, width_from) = config::width();
    let (warn, warn_from) = config::warn_after();
    let (again, again_from) = config::warn_again_after();
    let (color, color_from) = config::color();

    let slots_said = match slots {
        Some(n) if n > 0 => format!("{n} queued jobs at once"),
        _ => "no cap".to_string(),
    };
    let (project, path) = jobbox::gain::project();
    let shell = match jobbox::run::shell_program() {
        jobbox::run::Shell::Posix(p) => format!("{p} -c"),
        jobbox::run::Shell::Cmd => "cmd /C".into(),
    };
    let global = config::path();

    // ONE ROW PER SETTING, AND IT CARRIES ITS OWN VALUE. The table used
    // to hold a sentence — "30s before detaching" — and nothing else, so
    // reading a setting back meant parsing English.
    let row = |name: &str, said: String, value: serde_json::Value, from: &str| {
        serde_json::json!({ "setting": name, "said": said, "value": value, "from": from })
    };
    Answer(
        serde_json::json!({
            "settings": [
                row("enabled",
                    if on { "yes".into() } else { "NO — jbx stays out of the way here".to_string() },
                    on.into(), on_from.as_str()),
                row("after", format!("{after:.0}s before detaching"), after.into(),
                    after_from.as_str()),
                row("allow_wait",
                    if waiting { "the agent may run `jbx wait` itself" }
                    else { "`jbx wait` is Monitor's; the agent's own is refused" }.to_string(),
                    waiting.into(), waiting_from.as_str()),
                row("mute_after", format!("{mute:.0}s of silence is mute"), mute.into(),
                    mute_from.as_str()),
                row("warn_after",
                    format!("{} in the background is called out", store::how_long(warn)),
                    warn.into(), warn_from.as_str()),
                row("warn_again_after",
                    format!("{} before the same job is called out again", store::how_long(again)),
                    again.into(), again_from.as_str()),
                row("slots", slots_said, slots.into(), slots_from.as_str()),
                row("width",
                    width.map(|w| format!("{w} columns")).unwrap_or_else(|| "auto".into()),
                    width.into(), width_from.as_str()),
                row("color",
                    match color {
                        Some(true) => "always".into(),
                        Some(false) => "never".into(),
                        None => format!("auto — {} here", if jobbox::paint::wanted() {
                            "on"
                        } else {
                            "off, nothing is reading this as a terminal"
                        }),
                    },
                    color.into(), color_from.as_str()),
                row("dir", dir.display().to_string(), dir.display().to_string().into(),
                    dir_from.as_str()),
                row("integration.rtk.compose", compose.as_str().to_string(),
                    compose.as_str().into(), compose_from.as_str()),
            ],
            "client": store::client(),
            "project": project,
            "project_path": path,
            "shell": shell,
            "rtk_on_the_path": which_rtk(),
            "global_config": global.display().to_string(),
            "global_config_exists": global.exists(),
            "project_config": config::project_path().map(|p| p.display().to_string()),
            "project_config_would_be":
                format!("{}/.jbx.yaml", config::project_root().display()),
        }),
        0,
    )
    .show(how, |v| {
        jobbox::outln!("  {:<24} {:<34} {}", "setting", "value", "from");
        for r in v["settings"].as_array().map(Vec::as_slice).unwrap_or_default() {
            jobbox::outln!("  {:<24} {:<34} {}",
                           text(r, "setting"), text(r, "said"), text(r, "from"));
        }
        jobbox::outln!();
        jobbox::outln!("  {:<24} {}", "client", text(v, "client"));
        jobbox::outln!("  {:<24} {}  ({})", "project", text(v, "project"), text(v, "project_path"));
        // WHICH SHELL WILL RUN A LINE. On Windows the answer decides
        // whether anything works at all — the hook quotes for a POSIX
        // shell, so the runner has to be one.
        jobbox::outln!("  {:<24} {}", "shell", text(v, "shell"));
        jobbox::outln!("  {:<24} {}", "rtk on the PATH",
                       if v["rtk_on_the_path"] == true { "yes" } else { "no" });
        jobbox::outln!();
        // WHERE TO EDIT, ALWAYS — including when the file is not there.
        // A reader who wants to change something needs the path more
        // than they need to be told the path does not exist yet.
        jobbox::outln!("  global config   {}{}", text(v, "global_config"),
                       if v["global_config_exists"] == true { "" } else { "   (not written yet)" });
        match v["project_config"].as_str() {
            Some(local) => jobbox::outln!("  this project    {local}"),
            None => jobbox::outln!("  this project    {}   (none — jbx works everywhere by default)",
                                   text(v, "project_config_would_be")),
        }
    })
}

/// Whether rtk is reachable. Asked by running it, not by guessing from a
/// path: what matters is whether it ANSWERS.
fn which_rtk() -> bool {
    std::process::Command::new("rtk")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Whether a word is one of our ids: `j` and seven hex digits, exactly.
///
/// No command looks like this, which is what lets `fg` take either
/// without a flag to disambiguate — and what makes a typo fall through
/// to "run this line" rather than to a wrong job.
/// NOTE A GESTURE THAT ONLY A NAME MADE POSSIBLE.
///
/// Only for a job that actually LET GO. Reaching for one that never
/// detached is reaching for something the caller was standing over
/// anyway — it needed no name and proves nothing about wrapping.
///
/// Silent when the id is unknown: this is bookkeeping beside the verb,
/// and a failed lookup is the verb's business to report, not ours.
/// A CLIENT BY NAME, OR CLAUDE — and an unknown name is refused loudly.
///
/// A settings file spells the name out, so a typo must not be read as
/// "the default": a hook speaking the wrong dialect answers nothing and
/// looks perfectly healthy, which is the failure this table exists for.
/// EVERY CLIENT THIS BINARY CAN ANSWER, read off the same table the hook
/// consumes — so a name printed here is a name that works.
fn list_dialects(how: &Flags) -> i32 {
    let this_binary = std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok());
    let this_version = env!("CARGO_PKG_VERSION");
    let rows: Vec<serde_json::Value> = jobbox::dialect::DIALECTS
        .iter()
        .map(|d| {
            serde_json::json!({
                "name": d.name,
                "tool": d.tool,
                "before_tool": d.before_tool,
                "settings": d.home_dir,
                "reports_unasked": d.turn_end.is_some(),
                "turn_end": d.turn_end,
                "turn_end_declared": jobbox::init::declares_turn_end(d),
                "hook": declared_hook(d, this_binary.as_deref(), this_version),
            })
        })
        .collect();
    Answer(serde_json::Value::Array(rows), 0).show(how, |v| {
        for d in v.as_array().into_iter().flatten() {
            let quiet = d["reports_unasked"] != true;
            jobbox::outln!(
                "{:<8} {:<20} {:<12} {}{}",
                d["name"].as_str().unwrap_or(""),
                d["tool"].as_str().unwrap_or(""),
                d["before_tool"].as_str().unwrap_or(""),
                match d["settings"].as_str().unwrap_or("") {
                    // NAMED AS A LIMIT, NOT LEFT BLANK. `jbx hook <name>`
                    // answers these; only `jbx init` cannot declare them,
                    // because each keeps its hooks in a file of another
                    // shape. A blank column reads as "nothing to say".
                    "" => "declare by hand".to_string(),
                    dir => format!("~/{dir}/settings.json"),
                },
                if quiet { "  (no unasked endings)" } else { "" },
            );
            let h = &d["hook"];
            let at = |key: &str| h[key].as_str().unwrap_or("?").to_string();
            let said = if h["checkable"] != true {
                "not checkable here: jbx does not know where this client keeps its hooks".to_string()
            } else if h["declared"] != true {
                format!("not declared in {}", at("file"))
            } else if h["exists"] != true {
                format!("declared, but {} does not exist", at("binary"))
            } else if h["version"].is_null() {
                format!("declared, but {} did not answer --version within 3s", at("binary"))
            } else {
                let mut s = format!("declared: {} answers jbx {}", at("binary"), at("version"));
                if h["is_this_binary"] != true {
                    s.push_str(", not this binary");
                }
                if h["same_version"] != true {
                    s.push_str(&format!(" — this one is {}", at("this_version")));
                }
                s
            };
            jobbox::outln!("         {said}");
            // WHETHER ANYTHING WILL NAME A LINE LEFT RUNNING. It rides
            // one event, and a machine without that event declared used
            // to look exactly like one with it: installed, wrapping,
            // and silent about loops that had been polling for hours.
            if h["declared"] == true {
                match (d["turn_end"].as_str(), d["turn_end_declared"].as_bool()) {
                    (Some(end), Some(false)) => jobbox::outln!(
                        "         {end} is not declared: nothing will name a job left running for hours — `jbx init`"
                    ),
                    (None, _) => jobbox::outln!(
                        "         this client has no event to name a job left running for hours on"
                    ),
                    _ => {}
                }
            }
        }
    })
}

/// WHAT IS REALLY DECLARED FOR ONE CLIENT, and whether it answers.
///
/// The listing used to name the file a hook belongs in and say nothing of
/// what was in it. On 10/09 the hook pointed at a jbx two versions behind
/// the published one, and nothing said so: "gain looks broken" found it.
/// So this reads the file, follows the declared command to its binary, and
/// asks that binary its version. It never writes.
fn declared_hook(
    d: &jobbox::dialect::Dialect,
    this_binary: Option<&std::path::Path>,
    this_version: &str,
) -> serde_json::Value {
    let Some((file, commands)) = init::declared_hooks(d) else {
        return serde_json::json!({ "checkable": false });
    };
    let Some(command) = commands.first() else {
        return serde_json::json!({
            "checkable": true, "file": file.display().to_string(), "declared": false,
        });
    };
    let binary = command.split_whitespace().next().unwrap_or("");
    let exists = std::path::Path::new(binary).is_file();
    let version = if exists { version_of(binary) } else { None };
    let is_this = this_binary.is_some()
        && std::fs::canonicalize(binary).ok().as_deref() == this_binary;
    serde_json::json!({
        "checkable": true,
        "file": file.display().to_string(),
        "declared": true,
        "declarations": commands.len(),
        "command": command,
        "binary": binary,
        "exists": exists,
        "version": version,
        "is_this_binary": is_this,
        "this_version": this_version,
        "same_version": version.as_deref() == Some(this_version),
    })
}

/// THE VERSION A DECLARED BINARY ANSWERS, or nothing within three seconds.
///
/// A half-written binary once froze every command of a session. The one
/// being listed may be exactly that, and the listing must not freeze with
/// it: past the deadline it is stopped, and said not to have answered.
fn version_of(binary: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    // `jbx 0.18.0` — the second word is the version.
    out.split_whitespace().nth(1).map(str::to_string)
}

fn dialect_named(want: Option<&str>) -> Option<&'static jobbox::dialect::Dialect> {
    let want = want.unwrap_or("claude");
    let found = jobbox::dialect::of(want);
    if found.is_none() {
        let known: Vec<&str> = jobbox::dialect::DIALECTS.iter().map(|d| d.name).collect();
        eprintln!("jbx: no dialect for {want:?} — known: {}", known.join(", "));
    }
    found
}

fn note_grip(id: &str, verb: &str) {
    // `detached` IS THREE-VALUED, and the third value matters: a
    // record written before the field existed says None, never false.
    // Treating that as "did not detach" would assert something nobody
    // observed, so it simply does not count.
    if store::read_record(id).and_then(|r| r.detached) == Some(true) {
        jobbox::gain::record_touch(id, verb);
    }
}

fn looks_like_an_id(word: &str) -> bool {
    store::looks_like_an_id(word)
}

/// `jbx why` — THE REASONING, WHERE THE BINARY IS.
///
/// A downloaded binary has no repository to read, and the message that
/// detaches a command has no room to argue. This is where the argument
/// lives: why it wraps everything, why waiting is the cost, and what to
/// do when you genuinely cannot go on without the result.
/// `jbx how` — THE GESTURES, in the order you meet them.
///
/// The third door. `help` is the map, `why` is the reasoning, and this
/// is what to actually DO — which used to live scattered through `why`,
/// where someone looking for an instruction had to read an argument to
/// find it.
fn how_to(how: &Flags) -> i32 {
    let text = "\
jbx — how to work with it

A JOB JUST DETACHED
  Do not wait for it. Go do the next thing; its ending is announced and
  will reach you on a later turn without you looking.

      jbx help <id>            what to do with THAT job, lines to copy

WHEN THERE IS GENUINELY NOTHING ELSE TO DO
  Do not poll — polling is waiting with extra steps, and it spends a turn
  per look. {WAITING}

  Cover the failures too. A watch that speaks only on success is silent
  through a crash, and silence looks exactly like \"still running\".

WHEN YOU WANT TO STOP IT
  Detaching is what gave the line a NAME, and the name is the only way to
  reach it while it runs. A foreground line has none: once it starts you
  are committed to whatever it does, up to its timeout.

      jbx list                 what is running, and under which id
      jbx kill <id>            stop it, AND everything it started

  That last part is not decoration. A shell line is normally one process
  that spawns others; signalling the parent alone leaves the real work
  running under a new one.

WHEN YOU REALLY CANNOT GO ON WITHOUT THE RESULT
  Say so, rather than fighting the tool:

      jbx fg -- '<line>'       never lets go
      jbx fg <id>              bring a detached job back to the front

  It is counted, so the habit stays visible. `jbx gain` says what it cost.

  NOT `timeout 28 <line>` to stay under the cut. A check killed half way
  prints nothing, and behind a pipe it exits 0: a build that never
  finished reads exactly like a clean one. Let it detach instead.

WHEN THE WORK HAS NOT STARTED YET
  A line already running cannot be held back. Work you are ABOUT to file
  can be — that is the other door, and the only one that takes a name:

      jbx queue '<intent>' -- '<line>'
      jbx queue '<intent>' --lane <name> -- '<line>'
                               one at a time with every job naming <name>
      jbx queue '<intent>' -- 'a && b'
                               b only once a has succeeded: one job
      jbx slots 4              how many queued jobs may run at once

  NOT `while pgrep -f <name>; do sleep …` to wait for another job. The
  loop's own command line holds <name>, so it finds itself and never
  ends. A lane, or one job, says the same thing and cannot.

READING WHAT HAPPENED
      jbx ps                   what is running, here
      jbx status <id>          state, exit code, where its log is
      jbx tail <id> [-f]       what it printed
      jbx gain                what takes time — a ceiling, not a receipt

  `jbx help` is the map. `jbx why` is the reasoning behind all of this.";
    // THE WAITING GESTURE BY ITS NAME — see `signals::discipline`. Under
    // Claude Code a bare `jbx wait` from Bash is refused, background or
    // not, so "a BACKGROUND command" sent the reader into the refusal.
    let waiting = match jobbox::harness::here().and_then(|h| h.backgrounder) {
        Some(into) => format!("\
Hand the waiting to {into} — not to a Bash call,
  background or not: a bare `jbx wait` from Bash is refused.

      jbx wait <id>            give this to {into}. It exits when the job
                               does and carries its exit code, so its
                               ending wakes you.
      jbx watch --json         one line per job event, for {into} when
                               several are out. It ENDS BY ITSELF when
                               nothing is left running."),
        None => "\
Hand the waiting to whatever runs your commands:

      jbx wait <id>            as a BACKGROUND command, not a foreground
                               one. It exits when the job does and carries
                               its exit code, so its ending wakes you.
      jbx watch --json         one line per job event, for a monitor. It
                               ENDS BY ITSELF when nothing is left running."
            .to_string(),
    };
    let mut text = text.replace("{WAITING}", &waiting);
    // UNDER CLAUDE CODE'S AUTO MODE, A REWRITTEN LINE IS SOMETIMES REFUSED
    // UNREVIEWED: the classifier read the line before the hook rewrote it,
    // and says its review does not cover what would run (#5035). Seen
    // twice in a session of several dozen rewritten calls, and resending
    // the rewritten line went through each time. Said here because the
    // harness's own message reads like a judgment on the command, and an
    // agent that takes it for one drops work that was never refused.
    if jobbox::harness::here().is_some_and(|h| h.client == "claude") {
        text.push_str("\n\n\
WHEN AUTO MODE SAYS A HOOK CHANGED THE INPUT
  Not a judgment on the command: the review ran before jbx rewrote it.
  Send the rewritten line back EXACTLY as the refusal quotes it, and ALONE
  in that message — calls sent beside it are refused with it. It goes
  through; if it is refused a second time, stop and say so.");
    }
    Answer(serde_json::json!({ "text": text }), 0)
        .show(how, |v| jobbox::outln!("{}", v["text"].as_str().unwrap_or("")))
}

fn why(how: &Flags) -> i32 {
    let text = "\
jbx — why it does that

WHY IT WRAPS EVERY COMMAND
  Because what makes a line slow is not knowable before it runs. A list of
  \"commands worth backgrounding\" is a prediction, and that prediction was
  measured on 136 real calls and refused: no rule at any threshold recovered
  more than 0.7 of the 28 minutes spent waiting, because four of the five
  long shapes had been seen exactly once. By the time a rule knows a command
  is slow, you have already waited through it — and it does not come back.

  So jbx guesses nothing. It runs the line and finds out.

WHY LETTING GO COSTS YOU NOTHING
  Because the ending is ANNOUNCED. A model hears it on a later turn, a person
  when the session stops. Nobody has to remember to look — which is the whole
  reason sitting and waiting is waste: the result comes to you.

  A tool that backgrounded things without telling you would just have moved
  the waiting somewhere you cannot see it.

WHY ASKING FOR THE FOREGROUND IS ALLOWED
  Sometimes you really cannot go on without the answer, and pretending
  otherwise would make the tool something to fight. So saying so is a
  first-class gesture — and it is COUNTED, which is the point. A habit of
  reaching for it becomes visible instead of invisible.

WHY THERE ARE TWO DOORS
  `run` wraps a command that was going to run either way. It holds nothing
  back, so there is nothing to queue and no cap to apply — detaching a line
  does not change how many processes exist.

  `queue <intent> -- '<line>'` takes work that has NOT started. That can wait
  its turn, so `jbx slots` holds it: a loop that files fifty jobs does not
  start fifty at once. It is also the only place a name is required.

WHAT THE NUMBER MEANS
  `jbx gain` says how much time was SAVED — and it means time that ran
  while you were free, not time that vanished. It already subtracts what
  you handed back to `jbx wait`, which is the honest half most tools skip.

  What it cannot see is you waiting some OTHER way. So it is a ceiling,
  made as tight as the evidence allows, and not a receipt.

WHAT IT NEVER DOES
  It never loses an exit code, never holds output back until the end, and
  never breaks a command to save a token. Where there is a terminal, it hands
  the line straight to a shell and stops existing.

WHY LETTING GO IS ALSO WHAT GIVES YOU A GRIP
  Detaching is usually described as time handed back. It is also the moment
  the line acquires a NAME — and the name is the only way to reach it while
  it still runs. A foreground line has none: once it starts you are committed
  to everything it does, right up to its timeout, including the part you
  would have stopped had you known.

  Measured on 08/09/2026: a three-step line detached at sixty seconds; the
  freed turn was spent reading a document that said the third step would
  create something billable and unusable. It was killed between the second
  step and the third. Nothing had judged that line long — that is the point.

WHY WAITING IS THE THING TO AVOID
  Because the result comes to you. Standing over a detached job buys nothing
  that the announcement does not already give you, and it costs the whole
  duration twice: your attention, and the tokens of a session doing nothing.

  Polling is the same waiting in other clothes, and it spends a turn per
  look. There is a way to hand the waiting over instead — `jbx how` says
  which, since that is a gesture and this page is only the reasoning.

  `jbx help` is the map, `jbx how` is the gestures, and this is the argument
  behind both.";
    // PROSE IS STILL A VALUE. One field rather than none, so that the
    // rule "every verb answers something a machine can read" has no
    // exceptions to remember.
    Answer(serde_json::json!({ "text": text }), 0)
        .show(how, |v| jobbox::outln!("{}", v["text"].as_str().unwrap_or("")))
}

/// `jbx help <id>` — WHAT TO DO WITH THIS JOB, RIGHT NOW.
///
/// The other half of `why`. The detachment message used to carry this
/// list, which made it four lines longer than the thing it was trying to
/// say — and the thing it was trying to say is "do not wait". Given an
/// id it answers about that job, so the lines can be copied as they are.
fn help_for(id: &str, flags: &Flags) -> i32 {
    // AND IT HAS TO EXIST. "What you can do with j1234567, which is
    // running in the background" was printed for any eight characters
    // shaped like an id — a sentence stating as fact something nobody
    // had looked up.
    let Some(record) = store::read_record(id) else {
        eprintln!("jbx: {id} is unknown — `jbx list` says what there is.");
        return 1;
    };
    let state = describe(&store::state_of(&record));
    // A MACHINE WANTS THE COMMANDS, A PERSON WANTS THE SENTENCE.
    // Both are built from this one list, so neither can go stale
    // while the other is updated.
    let offers: Vec<(String, &str)> = vec![
        (format!("jbx status {id}"), "where it is, and its exit code once it lands"),
        (format!("jbx tail {id}"), "what it has printed so far"),
        (format!("jbx tail {id} -f"), "… and keep watching"),
        (format!("jbx wait {id}"),
         if record.agent.is_some() {
             "run it in front of you: you are a subagent, and your turn ending ends you"
         } else {
             "give this to Monitor: it ends when the job does, and that wakes you"
         }),
        (format!("jbx kill {id}"), "stop it, and everything it started"),
    ];
    // `fg <id>` ONLY WHERE IT IS NOT REFUSED: offering it under a Monitor
    // offered the way round the refusal `wait` gives.
    let mut offers = offers;
    if record.agent.is_some() || jobbox::harness::here().and_then(|h| h.backgrounder).is_none() {
        offers.insert(3, (format!("jbx fg {id}"), "bring it back to the foreground and watch it"));
    }
Answer(
        serde_json::json!({
            "id": id,
            "state": state,
            "commands": offers.iter().map(|(c, w)| serde_json::json!({
                "command": c, "what": w,
            })).collect::<Vec<_>>(),
            "advice": "You will be told when it ends, on a later turn. \
                       Go and do something else; come back to it then.",
        }),
        0,
    )
    .show(flags, |v| {
        jobbox::outln!("jbx: {id} — {}.\n", text(v, "state"));
        for c in v["commands"].as_array().map(Vec::as_slice).unwrap_or_default() {
            jobbox::outln!("  {:<22} {}", text(c, "command"), text(c, "what"));
        }
        if record.agent.is_some() {
            jobbox::outln!("\nYOU ARE A SUBAGENT: when your turn ends, you end, and nothing wakes");
            jobbox::outln!("you. Do what else you can, then run `jbx wait {id}` in front of you,");
            jobbox::outln!("and finish your work — commit, report — once it returns.");
        } else {
            jobbox::outln!("\nTHE USUAL ANSWER IS NONE OF THESE. You will be told when it ends, on a");
            jobbox::outln!("later turn — go and do something else. With nothing else to do, hand");
            jobbox::outln!("`jbx wait` to Monitor rather than polling, or running it in front of");
            jobbox::outln!("you: it ends when the job does, so the ending wakes you.");
        }
})
}

/// The line itself, beside the intent rather than instead of it.
///
/// BOTH COLUMNS, BECAUSE THEY ANSWER DIFFERENT QUESTIONS: the intent
/// says what somebody meant to do, the line says what is actually
/// running, and showing one of them left the other to guesswork.
///
/// `--full` prints the line as recorded. Without it the wrappers go —
/// `cd <root> &&`, `timeout <n>`, `rtk proxy` — because that is forty
/// characters of identical preamble standing where the difference
/// between two jobs should be. THE FINGERPRINT KEEPS THEM: what is
/// dropped here is reading room, and `gain` must still group on what ran.
/// HOW LONG AGO IT STARTED, which is the one instant every record
/// holds. A finished job otherwise carried no time at all: `finished
/// exit 0` reads the same for something that ended a minute ago and
/// something that ended yesterday, and a list is read to tell them
/// apart.
///
/// RELATIVE, NOT A CLOCK. A clock time is a timezone, and this program
/// carries no calendar to be right about one — `--json` publishes the
/// instant itself, which is where an exact answer belongs.
fn age(r: &store::Record) -> String {
    store::how_long(store::now() - r.started)
}

/// The name a CALLER gave, and nothing when the name was read off the
/// line: `store::read_record` derives that one, so equality with what it
/// would derive is exactly the question "did anybody say?".
fn given_name(r: &store::Record) -> &str {
    if r.intent == store::intent_of(&r.command) {
        ""
    } else {
        &r.intent
    }
}

fn shown_line(r: &store::Record, how: &Flags, width: usize) -> String {
    if how.full {
        return r.command.replace('\n', " ");
    }
    cut(&jobbox::gain::without_preamble(&r.command).replace('\n', " "), width)
}

/// Shorten to a column, and SAY SO with an ellipsis rather than stopping
/// mid-word as though that were the whole of it. `--full` and `--json`
/// are where the untruncated line lives.
fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    text.chars().take(width - 1).collect::<String>() + "…"
}

