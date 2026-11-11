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
  /land [TASK]     land what a task that didn't land on its own changed
  /discard [TASK]  throw away what a task that didn't land changed
  /undo [TASK]     undo a landed task
  /tasks           list the tasks
  /decisions       list the decision ledger
  /keep            keep this project's state in .polywright/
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
While a new project is set up, each step prints as it moves on, and a summary
when setting up is over; then a blank line, /quit or the end of the input
leaves, and a message keeps going with the Project Agent. Setting up waits for
your OK on each agent it proposes.
A blank line shows anything that arrived while you were typing. /stop works
while PolyWright is busy, and in a terminal /quit does too; anything else
typed then waits its turn. Piped input is taken one line at a time.
";
