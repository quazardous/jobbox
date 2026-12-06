//! WHERE A DETACHED LINE LEAVES ITS TRACES, and how it is found again.
//!
//! Three files per wrapped line, all named by its id: `<id>.log` holds
//! everything it printed, `<id>.json` what it was, `<id>.code` its exit
//! status once it has one. THE PRESENCE OF `.code` IS WHAT "FINISHED"
//! MEANS — not a process that is gone, because a process can vanish
//! without leaving anything, and the two have to be told apart.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Everything remembered about one wrapped line.
#[derive(Clone)]
pub struct Record {
    pub id: String,
    /// `true` for a job handed to `queue`, which waits for a slot and is
    /// announced whatever its duration. A wrapped line is neither.
    pub queued: bool,
    /// WHETHER THE LAUNCHER HAS LET GO YET.
    ///
    /// `running` said nothing about the difference between a line still
    /// held — output mirroring to whoever asked, and it may yet finish
    /// in time and vanish — and one that has been let go of, where only
    /// the log receives anything. They are not the same situation and
    /// they do not want the same next move.
    /// `None` when the record predates this field, and it stays `None`
    /// rather than becoming `false`: a record written by an older
    /// version has not told us, and answering "foreground" for it is
    /// asserting something nobody observed. Seen live — a job that had
    /// been let go of fifteen minutes earlier read as held.
    pub detached: Option<bool>,
    /// WHETHER WHOEVER WAS READING THE LAUNCHER WENT AWAY EARLY.
    ///
    /// Kept on the job because there may be nowhere else to say it: with
    /// `… 2>&1 | head -3` both streams are the closed pipe, and nothing
    /// the launcher prints can reach anybody. The record outlives that.
    pub mirror_cut: bool,
    /// WHETHER THIS ONE WAS NEVER MEANT TO BE LET GO OF.
    ///
    /// The hook gives a threshold of infinity to a line the harness is
    /// already running in the background: detaching underneath it would
    /// make the wrapper exit at the cut, and the harness would announce
    /// the work finished when it had barely started.
    ///
    /// Without this the record cannot tell such a job from one somebody
    /// is standing still for, and a listing shows both as `foreground`.
    /// A deliberate thirty-five-minute wait then reads as a hang — which
    /// is how this field came to exist.
    pub held: bool,
    pub pid: u32,
    pub command: String,
    pub intent: String,
    pub started: f64,
    pub client: String,
    pub cwd: String,
    /// THE PROJECT THIS BELONGS TO — the directory of the Claude Code
    /// that ran it, not the directory the command happened to stand in.
    ///
    /// Kept on the job because a list wants to show one project's work,
    /// and two sessions open on the same project are working on the same
    /// thing: scoping by session would hide half of it from each.
    pub project: String,
    /// `jbx queue --lane`: the lane this job waits its turn in, if any.
    pub lane: Option<String>,
    /// THE SUBAGENT THAT RAN IT, as the harness names it (`agent_id`).
    /// Without it, every job a session's agents left behind read as the
    /// session's own: nothing could say whose they were, so nothing could
    /// say they had been abandoned.
    pub agent: Option<String>,
}

/// What a record looks like right now, which is not stored anywhere: it
/// is read from the files each time, so nothing has to be kept in step.
pub enum State {
    /// HANDED OVER, NOT YET STARTED. Only a `queue` job is ever here: a
    /// wrapped line is already running before this tool has an opinion.
    Queued,
    Running { for_secs: f64, detached: Option<bool> },
    Finished { code: i32 },
    /// GONE WITHOUT A CODE — killed, or the machine went down under it.
    /// Named rather than shown as running forever, and never given a
    /// code of its own: inventing one would be indistinguishable from
    /// the command having really returned it.
    Lost,
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// The directory the traces live in.
///
/// `JBX_DIR` FIRST, because the caller is the one who knows where
/// they want their files — and because the tests need somewhere that is
/// not the user's real home. Otherwise the platform's usual place.
/// WHERE THE THROWAWAY LIVES: logs, job records, mailboxes, slot marks.
///
/// Named `cache` because that is what it is, and because the name is a
/// PROMISE: everything under here can be deleted without losing anything
/// that cannot be had again. That promise used to be broken — the
/// readings and the record of what `init` displaced sat in a directory
/// the system may empty at any hour, which is how weeks of measurement
/// and the ability to uninstall came to depend on nobody tidying up.
pub fn dir() -> PathBuf {
    root().join("cache")
}

/// WHERE WHAT CANNOT BE REPLAYED LIVES — the readings, and the record of
/// the hooks `init` moved aside. Beside the settings, not under a cache.
pub fn home() -> PathBuf {
    root()
}

/// WHAT `JBX_DIR` NAMES: the directory everything lives UNDER, not the
/// one jobs land in. `config` reports settings, and reporting a computed
/// subdirectory where a setting belongs invites somebody to set the
/// variable to it — which would then nest one level deeper every time.
/// WHERE EVERYTHING LIVES, and the one place that must not ask the
/// configuration where the configuration is.
///
/// This function READS the settings — `dir` may move the whole house —
/// so `config::path()` cannot be built on it. It was, for a few minutes
/// on 08/09/2026, and the resulting recursion ran inside the hook: every
/// command in the session hung, including the ones that would have said
/// why. The cycle is easy to reintroduce and impossible to notice from
/// the type system, so it is named here.
pub fn root() -> PathBuf {
    let here = crate::config::dir(platform_root()).0;
    // ONCE PER PROCESS, AND ONLY FOR THE DEFAULT HOME. Somebody who set
    // `dir` has said where things go; moving their files would be
    // answering a question they already answered.
    settle();
    here
}

/// RUN THE MOVE BEFORE ANYTHING READS. Once per process, and only for
/// the default home: somebody who set `dir` has said where things go.
///
/// CALLED FROM `config::path()` TOO, and that is the point. The move has
/// to happen before the settings are read, or the first run after an
/// upgrade answers from defaults while the file sits one directory away.
/// `config::path()` computes the home itself and asks nothing of the
/// settings, so calling this from there adds no cycle.
pub fn settle() {
    static MOVED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    MOVED.get_or_init(|| {
        let home = platform_root();
        // The default home only. A pinned `JBX_DIR` is an answer given.
        if std::env::var_os("JBX_DIR").is_none() {
            bring_the_old_house_over(&home);
        }
    });
}

/// MOVE WHAT THE OLD LAYOUT LEFT BEHIND, once, and say so.
///
/// jbx used to keep its readings and the record of the hooks `init`
/// displaced under `~/.cache`, whose contract is that it may be emptied
/// at any moment — so weeks of measurement and the ability to uninstall
/// depended on nobody tidying up. Its settings lived somewhere else
/// again, under a different name. This brings all three home.
///
/// A MOVE, NEVER A COPY FOLLOWED BY A DELETE. Interrupted halfway, a
/// copy leaves two truths and no way to tell which is current; a rename
/// leaves the file at exactly one of two places, both of which this
/// function knows how to find next time.
///
/// EACH STEP STANDS ALONE for the same reason: none of them is gated on
/// another having happened, so an interrupted migration simply finishes
/// on the next run rather than skipping what it missed.
fn bring_the_old_house_over(home: &Path) {
    let Some(user) = home.parent().map(PathBuf::from) else { return };
    let old_jobs = user.join(".cache").join("jbx").join("jobs");
    let old_conf = user.join(".config").join("jobbox").join("config.yaml");
    let cache = home.join("cache");

    let mut moved: Vec<String> = Vec::new();
    let mut carry = |from: PathBuf, to: PathBuf, what: &str| {
        if !from.exists() || to.exists() {
            return;
        }
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&from, &to).is_ok() {
            moved.push(what.to_string());
        }
    };

    // The whole cache first, as one rename where the filesystem allows.
    carry(old_jobs.clone(), cache.clone(), "logs and mailboxes");
    // Then the two that were never cache, from wherever they now are.
    for source in [cache.join("stats.jsonl"), old_jobs.join("stats.jsonl")] {
        carry(source, home.join("readings.jsonl"), "readings");
    }
    for source in [
        cache.join("displaced-hooks.json"),
        old_jobs.join("displaced-hooks.json"),
    ] {
        carry(source, home.join("displaced-hooks.json"), "the record of displaced hooks");
    }
    carry(old_conf, home.join("config.yaml"), "settings");

    if !moved.is_empty() {
        // SAID ON STDERR, not stdout: this can happen during a hook, and
        // a hook's stdout is a protocol.
        eprintln!("jbx: moved {} into {}", moved.join(", "), home.display());
    }
}

/// ONE HOME, WHERE IT WILL BE LOOKED FOR.
///
/// `~/.jobbox` rather than a cache directory and a config directory that
/// did not even agree on a name — one said `jbx`, the other `jobbox`.
///
/// It also puts jbx where its neighbours are. Every agent CLI it speaks
/// to keeps its own house in the same place: `~/.claude`, `~/.gemini`,
/// `~/.cursor`, `~/.factory`, `~/.copilot`. Being the one tool split
/// across three directories bought nothing and hid what mattered.
///
/// AND IT MAKES A BACKUP ONE DIRECTORY. That is the whole reason the
/// durable half is here at all.
fn platform_root() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|b| b.join("jobbox"));
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".jobbox"));
    base.unwrap_or_else(|| PathBuf::from(".jobbox"))
}

/// ADD ONE LINE TO A SHARED FILE, IN ONE WRITE.
///
/// Several processes append to the same file at once: every supervisor
/// ending a job, every command leaving its measurement. `writeln!` on a
/// `File` is not one write but one per formatted piece — per JSON token
/// for a `serde_json::Value` — and appends from separate processes
/// interleave between writes. Twenty jobs ending together lost 5 endings
/// in 160 and left 17 measurements in 200 unreadable, glued mid-token.
///
/// So the line is built whole, newline included, and handed over as one
/// buffer. A single short write to a file opened for append is not
/// interleaved with another on a local file system — `O_APPEND` on Unix,
/// `FILE_APPEND_DATA` on Windows — and that is all this promises. No lock:
/// a lock is one more way for every command to fail.
///
/// Several lines joined with `\n` go out the same way, as one batch.
///
/// IT NEVER FAILS OUT LOUD: its callers run behind the back of somebody
/// who has gone to do something else.
pub fn append_line(path: &Path, line: &str) {
    let mut whole = String::with_capacity(line.len() + 1);
    whole.push_str(line);
    whole.push('\n');
    if let Ok(mut file) = fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = io::Write::write_all(&mut file, whole.as_bytes());
    }
}

pub fn log_path(id: &str) -> PathBuf { dir().join(format!("{id}.log")) }
pub fn code_path(id: &str) -> PathBuf { dir().join(format!("{id}.code")) }
pub fn record_path(id: &str) -> PathBuf { dir().join(format!("{id}.json")) }
/// WRITTEN THE MOMENT A QUEUED JOB GETS ITS SLOT. Its absence is
/// what "still waiting its turn" means — a state that has to be
/// readable from outside, by a `list` that never spoke to the
/// supervisor holding the job.
pub fn started_path(id: &str) -> PathBuf { dir().join(format!("{id}.started")) }
/// THE EXIT CODE FOR A LINE THAT ENDED WITHOUT SAYING HOW.
///
/// Its supervisor went away without writing `<id>.code` — killed, or the
/// machine went down under it — so the line's own code is not knowable.
/// It used to be `1`, which is also the commonest way a command says it
/// failed, and a reader had no way to tell "the build failed" from "jbx
/// lost track of the build". 125 is what `git bisect` and `docker run`
/// use for the same distinction: the tool, not the thing it ran.
pub const NO_ENDING: i32 = 125;

/// WHEN THIS JOB WAS LAST CALLED OUT FOR RUNNING TOO LONG. Its absence
/// means never. Kept per job rather than per session, because two
/// runaway lines both deserve naming.
pub fn warned_path(id: &str) -> PathBuf { dir().join(format!("{id}.warned")) }
/// HOW LONG SOMEBODY SAID THIS ONE WOULD TAKE — `jbx expect`.
pub fn expected_path(id: &str) -> PathBuf { dir().join(format!("{id}.expect")) }
/// WHEN `jbx kill` STOPPED THIS ONE. A killed job's supervisor goes down
/// with it, so no exit code is ever written — and without this, `status`
/// could only offer "stopped, or the machine went down", the same words
/// for a deliberate act and an accident. Half of the code-less records
/// on one machine were jbx's own kills, described as a mystery.
pub fn killed_path(id: &str) -> PathBuf { dir().join(format!("{id}.killed")) }

/// SAY THAT jbx STOPPED IT. Written only after the process is observed
/// gone, so the marker never claims a kill that did not happen.
pub fn mark_killed(id: &str) {
    let _ = fs::write(killed_path(id), format!("{}", now()));
}

/// WHEN THE AGENT THAT RAN THIS ONE ENDED, while it was still running.
/// Written by the harness's `SubagentStop`, never guessed: an agent that
/// is merely quiet is not an agent that has gone.
pub fn orphaned_path(id: &str) -> PathBuf { dir().join(format!("{id}.orphaned")) }

pub fn mark_orphaned(id: &str) {
    let _ = fs::write(orphaned_path(id), format!("{}", now()));
}

/// SOMEBODY ASKED AFTER THIS ONE BY ITS ID — a `wait` or a `status`
/// while it ran. A line that ends in front of whoever ran it is erased
/// by its front, since nobody else was ever told its id; this marker is
/// how the front learns that somebody was (#5047).
pub fn waited_path(id: &str) -> PathBuf { dir().join(format!("{id}.waited")) }

pub fn mark_waited(id: &str) {
    if record_path(id).exists() && !code_path(id).exists() {
        let _ = fs::write(waited_path(id), format!("{}", now()));
    }
}

/// A `jbx fg` INSIDE THIS JOB'S LINE ASKED NOT TO BE LET GO OF (#5045).
/// The hook wraps `cd x && env -u V jbx fg -- '…'` whole, the inner `fg`
/// steps aside into this job, and only this marker tells the front that
/// the line it is holding asked to be held.
pub fn fg_asked_path(id: &str) -> PathBuf { dir().join(format!("{id}.fg")) }

/// WHAT A `jbx` INSIDE THIS JOB'S LINE HAD TO SAY, kept apart until the
/// line ends and then added to its log (#5044).
pub fn note_path(id: &str) -> PathBuf { dir().join(format!("{id}.note")) }

/// THE STOP THIS JOB ALREADY HELD BACK — a subagent's, once (#5046).
/// Once only, so a job that never ends cannot make its agent unstoppable.
pub fn stop_held_path(id: &str) -> PathBuf { dir().join(format!("{id}.stopheld")) }

/// Whether this job's id got out: its agent ended under it, so the
/// parent was told it, or somebody waited on it.
pub fn id_got_out(id: &str) -> bool {
    orphaned_path(id).exists() || waited_path(id).exists()
}

/// When this job's agent ended under it, if it did.
pub fn orphaned_at(id: &str) -> Option<f64> {
    fs::read_to_string(orphaned_path(id)).ok()?.trim().parse().ok()
}

/// When `jbx kill` stopped this job, if it did.
pub fn killed_at(id: &str) -> Option<f64> {
    fs::read_to_string(killed_path(id)).ok()?.trim().parse().ok()
}

/// THE LONGEST A JOB MAY BE EXPECTED TO TAKE.
///
/// NOT A ROUND NUMBER: `forget_older_than(24.0)` is called at the start
/// of every wrapped line, so a day is exactly as long as jbx keeps a
/// job's record. Expecting more would be promising on something this
/// program does not keep — and a line meant to run longer than jbx
/// remembers it is a service, which is a different tool's job.
pub const LONGEST_EXPECTATION: f64 = 24.0 * 3600.0;

/// Seconds this job was said to take, when somebody said.
pub fn expected_of(id: &str) -> Option<f64> {
    fs::read_to_string(expected_path(id)).ok()?.trim().parse().ok()
}

pub fn write_expected(id: &str, secs: f64) -> io::Result<()> {
    fs::write(expected_path(id), format!("{secs}"))
}

/// When this job was last called out, if it has been.
pub fn warned_at(id: &str) -> Option<f64> {
    fs::read_to_string(warned_path(id)).ok()?.trim().parse().ok()
}

pub fn note_warned(id: &str) {
    let _ = fs::write(warned_path(id), format!("{}", now()));
}

/// WHETHER NOBODY IS HOLDING THIS ONE.
///
/// Both halves count, and david settled it: `held` is the harness
/// running the line in the background itself, `detached` is jbx letting
/// go at the cut. Who put it there changes nothing about what is being
/// said — one does not launch a script that has no end. A record from
/// before the field existed says `None` and is not claimed either way.
pub fn nobody_is_watching(r: &Record) -> bool {
    r.held || r.detached == Some(true)
}

/// Seconds past which this job is called out — what it was expected to
/// take when somebody said, and the setting otherwise.
pub fn allowed_to_run(id: &str) -> f64 {
    expected_of(id).unwrap_or_else(warn_after)
}

/// HOW LONG A HAND-WRITTEN WAIT LOOP RUNS BEFORE IT IS CALLED OUT (#5032).
///
/// Thirty minutes, chosen on the ticket from the readings: of 1199
/// detached `until`/`while` loops that ended on their own, 4.8 % ran
/// longer — about one false call-out a day on the machine measured —
/// against 0.2 % caught by the two hours every other job gets. A loop
/// waits on something; past half an hour that something is usually not
/// coming, and the session had been announcing deliveries "in progress"
/// that were never going to start.
pub const WAIT_LOOP_CALLED_OUT_AFTER: f64 = 30.0 * 60.0;

/// The same, for this record: a wait loop nobody vouched for with
/// `jbx expect` gets the shorter horizon; everything else is unchanged.
pub fn allowed_to_run_record(r: &Record) -> f64 {
    match expected_of(&r.id) {
        Some(said) => said,
        // A QUARTER OF WHAT OTHER JOBS GET, NEVER MORE THAN HALF AN HOUR:
        // thirty minutes at the default two hours, and it follows a
        // `warn_after` set lower instead of outliving it.
        None if is_wait_loop(&r.command) => WAIT_LOOP_CALLED_OUT_AFTER.min(warn_after() / 4.0),
        None => warn_after(),
    }
}

/// WHETHER A LINE IS A HAND-WRITTEN WAIT: `until …` or `while …` that
/// sleeps. Recognised by its shape — a shape already seen, not a guess
/// at how long anything will take — once any `cd … &&` preamble is
/// stripped. Shared by the call-out above and by the detach message,
/// which offers the built-in wait in its place (#5037).
pub fn is_wait_loop(line: &str) -> bool {
    let body = crate::gain::without_preamble(line).trim_start();
    (body.starts_with("until ") || body.starts_with("while ")) && body.contains("sleep")
}

/// THE JOB A WAIT LOOP POLLS, when it names one: the first word shaped
/// like an id that follows a `jbx` in the line. Only asked of a line
/// `is_wait_loop` already recognised.
pub fn job_polled_by(line: &str) -> Option<String> {
    let mut ours = false;
    line.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '/' && c != '.')
        .find(|w| {
            // THE STEM, AS `hook::is_us` READS IT: on Windows we are
            // written `…/jbx.exe`, and comparing whole names missed it —
            // caught by CI there, invisible here.
            let stem = std::path::Path::new(w).file_stem().and_then(|n| n.to_str());
            if stem.is_some_and(|n| n.eq_ignore_ascii_case("jbx")) {
                ours = true;
                return false;
            }
            ours && looks_like_an_id(w)
        })
        .map(str::to_owned)
}

/// A duration a person reads, not a number of seconds.
pub fn how_long(secs: f64) -> String {
    match secs.max(0.0) {
        s if s < 90.0 => format!("{s:.0}s"),
        s if s < 5400.0 => format!("{:.0}m", s / 60.0),
        s if s < 172_800.0 => format!("{:.0}h", s / 3600.0),
        s => format!("{:.0}d", s / 86400.0),
    }
}

/// A NEW ID, SHORT AND UNMISTAKABLE.
///
/// Seven hex characters behind a `j`, so it cannot be read as a number
/// and cannot collide with anything a queue numbers sequentially. Drawn
/// from the clock and the process id rather than a random generator: a
/// dependency for seven characters is a dependency to keep up to date
/// forever, and two ids only have to differ, not be unguessable.
pub fn mint() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 20))
        .unwrap_or(0);
    format!("j{:07x}", (nanos ^ (std::process::id() as u64) << 13) & 0xfff_ffff)
}

/// A NAME FOR A LINE NOBODY NAMED.
///
/// Nothing wrapped a command with an intent in mind — it was wrapped
/// because it turned out to be slow — so the name has to come from the
/// line itself. The first few words are what a reader recognises three
/// hours later, and never a hash: this is read by people.
/// Whether a stored name was read off the line rather than given.
///
/// It is one when it is the HEAD OF ITS OWN COMMAND — four words that
/// say nothing the line does not already say. A sentence somebody wrote
/// is not, which is the whole distinction. Every past shape of the rule
/// is tried, because that is exactly what an old record holds.
fn was_derived(command: &str, stored: &str) -> bool {
    let head = flat(stored.trim_end_matches('…'));
    if head.is_empty() {
        return true;
    }
    let command = flat(command);
    [
        command.as_str(),
        crate::gain::without_leading_cd(&command),
        crate::gain::without_preamble(&command),
    ]
    .iter()
    .any(|shape| shape.starts_with(&head))
}

/// One line, single-spaced, so two spellings of the same words compare.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn intent_of(line: &str) -> String {
    // THE WRAPPERS ARE NOT THE NAME OF THE WORK. A line arrives inside
    // `cd <root> &&` from the harness and often `timeout <n>` and `rtk
    // proxy` besides, so the first four words named the envelope —
    // `cd /home/…/bms && t…`, then `timeout 300 rtk proxy`. Neither says
    // what is running.
    let line = crate::gain::without_preamble(line);
    let short: String = line.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
    if short.chars().count() > 58 {
        short.chars().take(57).collect::<String>() + "…"
    } else if short.is_empty() {
        "(empty)".into()
    } else {
        short
    }
}

/// WHO IS ASKING. One definition, in `signals`, because the name is a
/// mailbox address before it is anything else — and two ways of spelling
/// one address is how endings come to be deposited where nobody reads.
pub fn client() -> String {
    crate::signals::client()
}

pub fn write_record(r: &Record) -> io::Result<()> {
    let value = serde_json::json!({
        "id": r.id, "pid": r.pid, "command": r.command, "intent": r.intent,
        "started": r.started, "client": r.client, "cwd": r.cwd,
        "queued": r.queued, "mirror_cut": r.mirror_cut, "detached": r.detached,
        "held": r.held,
        "project": r.project,
        "lane": r.lane,
        "agent": r.agent,
    });
    fs::write(record_path(&r.id), value.to_string())
}

pub fn read_record(id: &str) -> Option<Record> {
    let raw = fs::read_to_string(record_path(id)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some(Record {
        id: v["id"].as_str()?.to_string(),
        queued: v["queued"].as_bool().unwrap_or(false),
        mirror_cut: v["mirror_cut"].as_bool().unwrap_or(false),
        // FALSE FOR A RECORD WRITTEN BEFORE THIS EXISTED, which is the
        // safe direction: it says "ordinary job", and the worst that
        // costs is the old reading of an old job.
        held: v["held"].as_bool().unwrap_or(false),
        detached: v["detached"].as_bool(),
        pid: v["pid"].as_u64().unwrap_or(0) as u32,
        command: v["command"].as_str().unwrap_or("").to_string(),
        // A DERIVED NAME IS A RENDERING, NOT A RECORDING.
        //
        // It was stored as it was computed, so every record kept the
        // name whichever binary wrote it happened to derive — a store
        // read on one afternoon held three generations of the rule at
        // once, and the older rows named `cd /home/…` for ever. What the
        // caller SAID is data and is kept; what was read off the line is
        // read off the line again, here, and improves with the rule.
        intent: {
            let command = v["command"].as_str().unwrap_or("");
            let stored = v["intent"].as_str().unwrap_or("");
            if was_derived(command, stored) { intent_of(command) } else { stored.to_string() }
        },
        started: v["started"].as_f64().unwrap_or(0.0),
        client: v["client"].as_str().unwrap_or("default").to_string(),
        cwd: v["cwd"].as_str().unwrap_or("").to_string(),
        // A RECORD FROM BEFORE THIS FIELD reconstructs it from where it
        // stood, which is what the project used to be derived from
        // anyway — a fair reading rather than a blank.
        project: v["project"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| {
                crate::config::project_root_of(std::path::Path::new(
                    v["cwd"].as_str().unwrap_or("."),
                ))
                .display()
                .to_string()
            }),
        lane: v["lane"].as_str().map(str::to_string),
        agent: v["agent"].as_str().map(str::to_string),
    })
}

/// THE EXIT CODE IS WRITTEN WHOLE OR NOT AT ALL.
///
/// Written to a neighbouring name and then renamed, because `rename` is
/// the one filesystem operation that is atomic on both platforms. A
/// reader polling for `<id>.code` would otherwise be able to open it
/// after it was created and before the digits were in it, and read a
/// finished job with no code — the one state that means "it was killed".
pub fn write_code(id: &str, code: i32) -> io::Result<()> {
    let tmp = dir().join(format!("{id}.code.part"));
    fs::write(&tmp, code.to_string())?;
    fs::rename(&tmp, code_path(id))
}

/// The same, but never concluding LOST from a single look.
///
/// "Gone without leaving an exit code" is the one state a caller acts
/// on — `wait` and `fg` return failure for it — and it is also the one
/// that a race produces out of nothing: a supervisor between its last
/// write and its exit is momentarily neither running nor recorded. On a
/// slow machine that window is wide enough to be seen, which is how two
/// macOS runs disagreed about the same code.
///
/// So the absence has to persist. Anything else is answered at once;
/// only the alarming answer is asked twice.
pub fn settled_state(r: &Record) -> State {
    match state_of(r) {
        State::Lost => {
            std::thread::sleep(std::time::Duration::from_millis(250));
            state_of(r)
        }
        other => other,
    }
}

pub fn state_of(r: &Record) -> State {
    if let Ok(text) = fs::read_to_string(code_path(&r.id)) {
        if let Ok(code) = text.trim().parse::<i32>() {
            return State::Finished { code };
        }
    }
    // WAITING ITS TURN ONLY COUNTS IF SOMETHING IS STILL WAITING. This
    // branch used to answer before the liveness check, so a queued job
    // whose supervisor had been killed read "waiting for a slot" for
    // ever — and `wait` on it blocked for ever with it. Stopping a job
    // that has not started is a legitimate thing to do, and the state it
    // leaves has to say so.
    if r.queued && !started_path(&r.id).exists() {
        return if alive_and_ours(r) { State::Queued } else { State::Lost };
    }
    if alive_and_ours(r) {
        State::Running { for_secs: now() - r.started, detached: r.detached }
    } else {
        State::Lost
    }
}

/// WHETHER THAT PID CAN STILL BE THE PROCESS THIS JOB STARTED.
///
/// `alive` asks the kernel about a NUMBER, and a number is all a record
/// keeps. The doc above says pid reuse is survivable because a finished
/// job is known by its recorded code — and that holds right up until the
/// machine goes down, which is the one ending that writes no code at
/// all: the supervisor that would have written one goes with it.
///
/// What is left then is a record pointing at a pid the kernel is free to
/// hand out again, and it does. Seen on 12/09/2026: a job from the
/// evening before read `background 73785s` twenty hours after its `make`
/// had finished, because its pid had been given to a container shim that
/// started seven minutes after the reboot. `kill` on that record would
/// have signalled the shim — it signalled first and checked afterwards.
pub fn is_ours(r: &Record) -> bool {
    #[cfg(target_os = "linux")]
    {
        // NOTHING SURVIVES A REBOOT. A record older than the boot names
        // a process that cannot exist, whatever `/proc` says about its
        // number today.
        if let Some(booted) = booted_at() {
            if r.started < booted {
                return false;
            }
        }
        // AND A THREAD IS NEVER ONE OF OURS. `/proc/<pid>` answers for a
        // thread as readily as for a process — which is why `ps -p` on
        // that shim printed nothing while this program read it as live.
        // Every job jbx starts is its own process, so a pid whose thread
        // group is led by another number rules itself out.
        match fs::read_to_string(format!("/proc/{}/status", r.pid)) {
            Ok(status) => tgid_of(&status).is_none_or(|tgid| tgid == r.pid),
            // GONE, which `alive` is the one to say.
            Err(_) => true,
        }
    }
    // THE OTHER SYSTEMS ARE NOT ASKED. Neither has a boot time that can
    // be read without spending a process, and the safe way to be wrong
    // is the one that keeps a record `prune` will drop later rather than
    // dropping one whose work is live.
    #[cfg(not(target_os = "linux"))]
    {
        let _ = r;
        true
    }
}

/// `alive`, asked about a job rather than about a number.
///
/// THIS IS THE ONE TO ASK. Reading `alive(r.pid)` straight is reading
/// the number, and the number can have moved on.
pub fn alive_and_ours(r: &Record) -> bool {
    is_ours(r) && alive(r.pid)
}

/// When this machine came up, in wall-clock seconds.
#[cfg(target_os = "linux")]
fn booted_at() -> Option<f64> {
    fs::read_to_string("/proc/stat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("btime "))
        .and_then(|value| value.trim().parse::<f64>().ok())
}

/// The process a thread belongs to, read from `/proc/<pid>/status`.
#[cfg(target_os = "linux")]
fn tgid_of(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Tgid:"))
        .and_then(|value| value.trim().parse().ok())
}

/// Whether a detached supervisor is still there.
///
/// It can be fooled by pid reuse, which is why it is never read alone: a
/// finished job is recognised by its RECORDED CODE, and this only
/// answers for one that left none.
#[cfg(target_os = "linux")]
pub fn alive(pid: u32) -> bool {
    // A ZOMBIE STILL HAS A `/proc` ENTRY, and existence was the whole
    // test. A process whose parent has gone is reparented to init and
    // reaped at once on an ordinary machine — but inside a container
    // whose pid 1 reaps nothing, a killed supervisor stays listed for
    // ever. The job then reads `queued` or `running` long after it was
    // stopped, which is exactly the failure the CI runners showed and
    // this machine could not.
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    // The state letter follows the closing parenthesis of the name,
    // which is where it has to be read from: a process can be called
    // `weird ) name`.
    match stat.rsplit_once(") ") {
        Some((_, rest)) => rest.split_whitespace().next() != Some("Z"),
        None => true,
    }
}

/// The other Unixes have no `/proc`, so they are asked with the tool
/// they all ship.
///
/// THIS WAS `cfg(unix)` AND READ `/proc` EVERYWHERE, which on macOS and
/// the BSDs is not a missing answer but a WRONG one: every finished job
/// would have read as "gone, no exit code" — the state that means it was
/// killed. A platform that cannot answer must say so, never guess, and
/// least of all guess the alarming value.
///
/// It costs a process per call, where Linux costs a `stat`. `state_of`
/// asks once per record, so a long `list` pays for it; that is the price
/// of not carrying a C dependency for one boolean.
#[cfg(all(unix, not(target_os = "linux")))]
pub fn alive(pid: u32) -> bool {
    std::process::Command::new("ps")
        .args(["-p", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(true)
}

#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    // No /proc, and no unsafe call to a Win32 API for one boolean: ask
    // the tool Windows ships for exactly this question. It prints the
    // process when it exists and an error when it does not.
    std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
        .unwrap_or(true)
}

/// BEFORE A RUNNING JOB IS CALLED MUTE.
///
/// Ten minutes, and it is a preference, so it is a setting.
pub fn mute_after() -> f64 {
    crate::config::mute_after().0
}

/// BEFORE A LONG-RUNNING JOB IS CALLED OUT. Two hours, and a setting.
pub fn warn_after() -> f64 {
    crate::config::warn_after().0
}

/// BEFORE THE SAME JOB IS CALLED OUT AGAIN. Half an hour, and a setting.
pub fn warn_again_after() -> f64 {
    crate::config::warn_again_after().0
}

/// How many seconds since this job wrote anything, or `None`.
///
/// LIVENESS IS READ FROM FILE FRESHNESS, not from a heartbeat the script
/// would have to emit. A heartbeat only ever works for scripts we write,
/// and whoever forgets it looks dead. Freshness rewards exactly what a
/// well-made script already does: the one that says where it is at gets
/// precise liveness for free, and the silent one gets "I do not know",
/// which is the honest answer.
pub fn silence(r: &Record) -> Option<f64> {
    if !matches!(state_of(r), State::Running { .. }) {
        return None;
    }
    let modified = fs::metadata(log_path(&r.id)).ok()?.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    Some(age.as_secs_f64())
}

/// WHETHER THIS JOB HAS NOT WRITTEN A SINGLE BYTE since it started.
///
/// A log never written keeps the date it was created, so by freshness
/// alone a job that has said nothing yet looks exactly like one that
/// spoke and then went quiet. They are not the same: the first is most
/// often a filter that prints only at the end (`| tail`) or output held
/// in a buffer — a testbox worker was read as dead for forty minutes
/// that way — and the second is the one that may really be stuck.
pub fn wrote_nothing(r: &Record) -> bool {
    fs::metadata(log_path(&r.id)).map(|m| m.len() == 0).unwrap_or(false)
}

/// WHICH OF THESE ARE STILL THERE — asked once for all of them.
///
/// `alive` is a `stat` on Linux and a PROCESS on Windows, where it shells
/// out to `tasklist`. The queue asks about every outstanding ticket on
/// every turn of a 200 ms wait, so ten waiters meant ten `tasklist`
/// launches five times a second — bearable where the answer is a `stat`,
/// and not where it is a process.
///
/// One listing answers for everybody, so the cost stops growing with the
/// length of the line.
pub fn alive_many(pids: &[u32]) -> std::collections::HashSet<u32> {
    #[cfg(target_os = "linux")]
    {
        pids.iter().copied().filter(|p| alive(*p)).collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let listing = live_pids();
        match listing {
            Some(live) => pids.iter().copied().filter(|p| live.contains(p)).collect(),
            // COULD NOT ASK: everything is assumed alive. Reclaiming a
            // ticket that is still held would let somebody jump the
            // line; leaving a dead one costs a wait that the next
            // successful listing ends.
            None => pids.iter().copied().collect(),
        }
    }
}

#[cfg(windows)]
fn live_pids() -> Option<std::collections::HashSet<u32>> {
    let out = std::process::Command::new("tasklist")
        .args(["/NH", "/FO", "CSV"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // "name","pid","session","#","mem" — the second field, and the
    // quoting is what makes it parseable without knowing the language
    // the rest of the line is written in.
    Some(
        text.lines()
            .filter_map(|l| l.split("\",\"").nth(1))
            .filter_map(|f| f.trim_matches('"').parse().ok())
            .collect(),
    )
}

#[cfg(all(unix, not(target_os = "linux")))]
fn live_pids() -> Option<std::collections::HashSet<u32>> {
    let out = std::process::Command::new("ps").args(["-A", "-o", "pid="]).output().ok()?;
    Some(
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter_map(|f| f.parse().ok())
            .collect(),
    )
}

pub fn all() -> Vec<Record> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir()) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if let Some(r) = read_record(stem) {
                out.push(r);
            }
        }
    }
    out.sort_by(|a, b| a.started.total_cmp(&b.started));
    out
}

/// THE PROCESSES THIS ONE IS RUNNING INSIDE, ourselves included.
///
/// Asked by anything that stops jobs in bulk: a wrapper somewhere above
/// us has a record like any other, and stopping it stops the command
/// doing the stopping. The chain is short — a handful of steps to the
/// session — so walking it costs nothing worth counting.
pub fn ancestors() -> std::collections::HashSet<u32> {
    let mut seen = std::collections::HashSet::new();
    let mut pid = std::process::id();
    for _ in 0..12 {
        if !seen.insert(pid) {
            break;
        }
        match parent_of(pid) {
            Some(up) if up > 1 => pid = up,
            _ => break,
        }
    }
    seen
}

#[cfg(target_os = "linux")]
fn parent_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // FIELD FOUR, AFTER THE COMMAND — which may itself contain spaces
    // and parentheses, so the split starts past the closing one.
    let tail = stat.rsplit_once(") ").map(|(_, t)| t)?;
    tail.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn parent_of(pid: u32) -> Option<u32> {
    let out = std::process::Command::new("ps")
        .args(["-o", "ppid=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// WINDOWS GETS THE WEAKER GUARANTEE, and it is written down rather than
/// pretended away.
///
/// Walking the chain there means a PowerShell CIM query per step, which
/// is seconds, not milliseconds — too much to spend on a guard against
/// an inconvenience. So `ancestors()` returns this process alone: a bulk
/// kill will not stop ITSELF, but it may stop the wrapper holding the
/// command that launched it. On Unix the whole chain is spared.
#[cfg(windows)]
fn parent_of(_pid: u32) -> Option<u32> {
    None
}

/// An id is `j` and seven hex digits and nothing else, which no command
/// and no other file in the store is.
pub fn looks_like_an_id(word: &str) -> bool {
    word.len() == 8
        && word.starts_with('j')
        && word[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// DROP ONE JOB'S TRACES, WHATEVER STATE IT IS IN.
///
/// The caller decides what deserves forgetting; this only does it. Kept
/// beside `forget_older_than` so the list of files that make up a job
/// lives in one place — a fifth file added one day and forgotten here is
/// a leak nobody would notice.
pub fn forget(id: &str) -> bool {
    let mut any = false;
    for path in [
        record_path(id),
        code_path(id),
        log_path(id),
        started_path(id),
        warned_path(id),
        expected_path(id),
        killed_path(id),
        orphaned_path(id),
        waited_path(id),
        stop_held_path(id),
        fg_asked_path(id),
        note_path(id),
        dir().join(format!("{id}.code.part")),
    ] {
        any |= fs::remove_file(path).is_ok();
    }
    any
}

/// HOW LONG A RECORD WITH NO EXIT CODE IS GIVEN THE BENEFIT OF THE
/// DOUBT.
///
/// Twice the day a finished record gets, and deliberately so: this one
/// may still be a job that is running, and mistaking that for a corpse
/// deletes the only trace of live work. Nothing is lost by waiting —
/// `jbx prune` is there for anybody who wants it gone now.
const UNRECOVERABLE_AFTER: f64 = 48.0 * 3600.0;

/// DROP THE TRACES OF LINES THAT ENDED LONG AGO.
///
/// A wrapper that wraps every command leaves files every time, so this
/// is not housekeeping: it is what stops `list` from being unreadable by
/// the end of a week. A job still running is never swept, however old —
/// age is not a reason to forget something that is still happening.
pub fn forget_older_than(hours: f64) -> usize {
    let cut = now() - hours * 3600.0;
    let mut gone = 0;
    for r in all() {
        if r.started > cut {
            continue;
        }
        // A RECORD WITH NO EXIT CODE IS EITHER STILL RUNNING OR A LIE,
        // and until now both were kept for ever: the sweep skipped
        // anything without a code file, so a job whose process died
        // without recording one sat in every listing looking like work
        // in progress until somebody ran `prune`.
        //
        // TWO HORIZONS, BECAUSE THEY ANSWER TO DIFFERENT THINGS. A
        // finished record goes after the caller's `hours` — `list`
        // promises a day of them, and that promise is what sets it. A
        // record with NO exit code is only considered at forty-eight,
        // twice as long: it might still be a job that is genuinely
        // running, and being wrong there means deleting the only trace
        // of live work.
        //
        // ASKING COSTS A PROCESS ON MACOS, which is the other reason to
        // ask late — a handful of records at most, and never the ones a
        // session is looking at. A pid that has since been reused
        // answers "alive" and the record is kept, which is the safe way
        // to be wrong.
        if !code_path(&r.id).exists()
            && (r.started > now() - UNRECOVERABLE_AFTER || alive_and_ours(&r))
        {
            continue;
        }
        forget(&r.id);
        gone += 1;
    }
    gone + forget_unreadable()
}

/// RECORDS THAT CANNOT BE READ, ONCE THEY ARE OLD ENOUGH TO BE DEAD.
///
/// `all()` skips a record it cannot parse, so the sweep above never saw
/// one — and an empty `.json`, left by a write cut short (a full disk
/// does it), stayed for ever with its empty log beside it: eight of them
/// a month old on one machine. Without a readable start time the file's
/// own age stands in, against the same horizon as any record with no
/// exit code.
fn forget_unreadable() -> usize {
    let Ok(entries) = fs::read_dir(dir()) else { return 0 };
    let cut = std::time::SystemTime::now()
        - std::time::Duration::from_secs_f64(UNRECOVERABLE_AFTER);
    let mut gone = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cut);
        if !old {
            continue;
        }
        // A MARKER WITH NO RECORD BESIDE IT. The front used to erase a
        // job file by file and forgot the markers (#5047): 24 of them sat
        // on one machine, naming jobs nothing else remembered.
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((stem, _)) = name.split_once('.') else { continue };
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            // ONLY WHAT IS SHAPED LIKE A JOB'S: the store holds other files.
            if looks_like_an_id(stem) && !record_path(stem).exists() && fs::remove_file(&path).is_ok() {
                gone += 1;
            }
            continue;
        }
        if read_record(stem).is_none() && forget(stem) {
            gone += 1;
        }
    }
    gone
}
