# Updating the Backlog (`docs/todo.md`, `docs/todo/`)

Remove completed items entirely from both `docs/todo.md` **and** the
domain document they link to (e.g. `docs/todo/bugs.md`,
`docs/todo/performance.md`). Do not strike through, mark as done, add a
"Status: Fixed" note, add an "— Implemented" suffix, or leave a "Note: X
has shipped" comment. The changelog is the sole record of what was
completed; the todo files are a backlog of what remains. If a section in
a domain document becomes empty, replace its content with a short "no
outstanding items" note rather than deleting the file. An item can be
listed in more than one sprint or feature set; remove every row that
names it.

**Sprint structure is not yours to delete.** Only remove rows that have
a numbered ID (e.g. `PM1`, `D8`, `A36`). Never remove release markers
(`**Release 0.7.0**`), sprint headings (`## Sprint N — …`), feature set
headings (`## WordPress`), or un-numbered process rows such as "Clear refactoring gate" — the
maintainer controls those and clears them when cutting a release.

**Deferring sub-steps.** If a task has multiple deliverables and you
complete some but defer others, you MUST file the deferred work as a new
task in the appropriate domain document and add it to the sprint table.
Deferred work that isn't filed is dropped work. If you believe a deferred
step is unnecessary, explain why and let the maintainer decide — don't
silently skip it.
