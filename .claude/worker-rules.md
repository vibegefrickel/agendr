- Never run a git command in this repo, not even a read-only one (`git status`, `git diff`,
  `git log`, `git rm --cached`, `git restore`). Read files to see changes. Delete files with `rm`.
  The maintainer does all git work.
- Follow AGENTS.md. Run `just check` before you report. Use no abbreviations. Keep pure code
  motion pure.
- Each bug fix comes with a regression test that fails without the fix.
- Do not edit AGENTS.md, README.md, CHANGELOG.md or docs/. Put notes for them in your report.
- Write code comments in Simplified Technical English: short sentences, active voice, simple
  present tense, no "should", "would", "may", "might" or "could".
