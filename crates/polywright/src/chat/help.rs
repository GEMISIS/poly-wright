//! What `/help` prints in `polywright chat`, and `polywright chat --help`
//! after its options.

/// `/help`.
pub const HELP: &str = "\
Type a message and press Enter. While a question is waiting, a plain message
answers it in your own words.
  /answer N|TEXT   answer the waiting question with option N, or in words
  /approve [NOTE]  let a task do what it asked to, once
  /approve WORD    answer a task's question with one of its listed words,
                   such as /approve keep; a bare /approve takes the first
  /approve step    ... and the same for the rest of the task's step
  /approve task    ... and the same for the rest of the task
  /approve all     let agents run commands without asking from now on
  /deny [NOTE]     refuse what a task asked to do
  /run once [N]    run job N you asked for here, once (the latest without N)
  /run always [N]  ... and let its panel's Run button run it without asking
  /run deny [N]    refuse to run it; /approve and /deny never answer a job
  /land [TASK]     land what a task that didn't land on its own changed
  /discard [TASK]  throw away what a task that didn't land changed
  /undo [TASK]     undo a landed task
  /tasks           list the tasks
  /decisions       list the decision ledger
  /keep            keep this project's state in .polywright/
  /continue        carry on setting the project up, when it is paused
  /panel TEXT      make a panel for what TEXT asks, arranged from your kinds
  /proposal TEXT   say what to change in the proposal being discussed
  /build           build that proposal's panel from its draft
  /later           set that proposal aside
  /decide [KIND]   have a small model choose how a kind's pieces are shown,
                   where nobody chose; without KIND, the only such kind
  /stop            stop the Project Agent's turn
  /quit            leave (tasks keep running in Leviath)
When a task needs a model none of yours has, it prints as a numbered model
request, and an agent the agent creator designed for your OK prints as a
numbered agent proposal; one count numbers both. N picks one; without it, the
latest one the command fits answers:
  /requests              list the open model requests and agent proposals
  /accept [N]            add the agent a proposal offers to this project
  /research [N] [key]    let PolyWright search the web for a model; this
                         installs web search tools for every agent (a one-way
                         door); key reads a Brave Search key from the next line
  /connect [N]           connect the provider it offers, with the key from the
                         next line when it takes one (/signin is the same)
  /script approve [N]    run the provider script found, which runs on this
                         machine (a one-way door), its key from the next line
  /script decline [N]    refuse that script
  /decline [N]           say no to what it asks; a proposed agent isn't added
  /dismiss [N]           drop it; a task waiting on it doesn't run
Keys are read only from piped input, never the terminal, where they would be
echoed, and are never shown or kept.
An inbox entry, a bug report the Project Agent drafted, an agent setting up
couldn't make, a file a task's landing left to you and a panel the Project
Agent proposed print numbered from the same count, each with its commands, and
/help lists those commands too while one waits.
While a new project is set up, each step prints as it moves on, and a summary
when setting up is over; then a blank line, /quit or the end of the input
leaves, and a message keeps going with the Project Agent. Setting up waits for
your OK on each agent it proposes. Opened again before setting up was over, a
project starts no new step of it: where one would start, setting up is paused
until /continue. A setup whose starting setup didn't make it into the project
pauses before the project's commands the same way.
A blank line shows anything that arrived while you were typing. /stop works
while PolyWright is busy, and in a terminal /quit does too; anything else
typed then waits its turn. Piped input is taken one line at a time.
";

/// What heads the lines `/help` adds while something waits that [`HELP`]
/// has no fixed line for.
pub const NOW_HEADING: &str = "Waiting for you now:\n";

/// `/help`'s lines while an inbox entry waits.
pub const INBOX_HELP: &str = "\
  /accept [N]            apply inbox entry N where it suggests
  /retarget [N] KIND/ID  point inbox entry N at another item
  /reject [N]            drop inbox entry N
";

/// `/help`'s lines while a bug report draft waits.
pub const REPORT_HELP: &str = "\
  /report send [N]       make bug report draft N and show exactly what would be
                         filed as a public issue on GitHub (GEMISIS/poly-wright);
                         nothing is sent until you answer yes
  /report drop [N]       drop the draft; nothing is sent
";

/// `/help`'s line while setting up offers to design an agent again.
pub const RETRY_HELP: &str = "\
  /retry [N]             have the agent creator design the agent setup retry N
                         names again (setup's Try again)
";

/// `/help`'s lines while a file of a task's landing waits for you.
pub const CONFLICT_HELP: &str = "\
  /resolve [N] mine      settle conflict N with your version (Keep mine)
  /resolve [N] theirs    ... with the task's (Use the task's, or for an undo,
                         Undo it anyway)
  /compare [N]           show your version against the task's; decides nothing
";

/// `/help`'s lines while a panel the Project Agent proposed waits.
pub const PANEL_HELP: &str = "\
  /accept [N]            keep proposed panel N in your workspace (Keep it)
  /decline N             remove it (Remove); a bare /decline never removes one
";
