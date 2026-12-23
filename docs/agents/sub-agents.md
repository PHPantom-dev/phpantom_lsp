# Sub-Agent Guidelines

Sub-agents are useful for parallelizing work **within a single task**,
not across tasks. For example, a sub-agent can fix compilation errors in
five files while the orchestrator fixes five others, all for the same
feature.

When spawning sub-agents:

- **Sub-agents must not run CI.** No `cargo nextest run`, `cargo clippy`,
  `cargo fmt --check`, or `php -l` in sub-agents. The orchestrating
  agent runs CI once after all sub-agent work is complete. This avoids
  redundant 30+ second build cycles per agent.
- **Sub-agents must not run builds just to check their work.** If a
  sub-agent needs to verify compilation, it should use the editor's
  diagnostics instead of `cargo build` or `cargo check`.
- **Assign non-overlapping files.** When multiple sub-agents edit code
  in parallel, each agent should own a distinct set of files. State
  which files each agent is responsible for in the spawn message.
- **Keep sub-agent scope small.** A sub-agent should do one focused task
  (e.g., "extract the shared helper into `diagnostics/helpers.rs` and
  update `unknown_classes.rs` to use it"). Broad tasks like "refactor all
  diagnostics" belong with the orchestrator.
- **Do not use sub-agents to read documents.** Reading files through a
  sub-agent is slow, expensive, and rarely provides anything useful
  compared to reading them directly. Only delegate document reading if
  you genuinely need a summary that would require reading far more than
  you need to know.
- **Never run project-wide rewrites in parallel.** A sub-agent that
  touches many files across the project (e.g. a search-and-replace
  renaming a utility function in 20+ files) will conflict with any other
  sub-agent that reads and writes overlapping files. Run project-wide
  rewrites as the sole active agent, or break them into batches of
  non-overlapping files assigned to separate agents.
