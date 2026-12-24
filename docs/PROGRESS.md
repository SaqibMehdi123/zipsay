# Progress

Last updated: 25 December 2026. Current phase: **0, research and plan**. There is no app yet.

## Where we are

| Phase | Status |
|---|---|
| 0. Research and plan | In progress |
| 1. Prototypes | Not started |
| 2. Seeing and acting | Not started |
| 3. Safety and stopping | Not started |
| 4. Built-in commands | Not started |
| 5. AI models | Not started |
| 6. Voice | Not started |
| 7. The 20 tasks | Not started |
| 8. First public release | Not started |
| 9. Offline models, Mac, Linux | Later |

**Done**
- Name, repository and licence
- Research into Skydive, similar apps, AI models, technology and security
- Direction: small, Windows-first, reliability before features
- First draft of the [20 tasks](TASKS.md) and the [overview](OVERVIEW.md)

**In progress**
- Double-checking the research and correcting mistakes
- Final choice of technology
- Security design

**Next**
- Prototypes that test the riskiest ideas
- Automated checks on every change

## Decisions

### 1. Do less, but do it reliably
**Why:** many free apps already try to do everything, and their bug reports show the same few failures. A shorter list lets us test each task properly.
**Cost:** we'll have fewer features than others for a while.

### 2. Windows first
**Why:** the similar projects we looked at get about half to four fifths of their downloads from Windows, and it's where many of the reported problems are. It's also what we can test by hand every day.
**Cost:** Mac and Linux users have to wait.

### 3. Safety before AI
**Why:** the part that says no should exist before the part that has ideas. Limits live in ordinary code, because a model can be tricked by text on the screen.
**Cost:** the first impressive demo comes later.

### 4. Built-in commands that don't need a model
**Why:** on a basic laptop, a local model may need many seconds for even one step. Simple commands should feel instant and work without an account.
**Cost:** we have to write and test each one.

### 5. Check the result, not the click
**Why:** saying "done" when nothing happened is one of the most common complaints about similar apps. Every action ends as done, failed or not sure.
**Cost:** a little extra time per step.

### 6. Only use paid plans where the provider allows it
**Why:** nobody should lose an account because of us. ChatGPT and GitHub Copilot offer official routes. Claude and Google plans don't, so they need an API key.
**Cost:** some people will need a separate key.

### 7. Apache 2.0 licence
**Why:** anyone can use and change the code, and it includes patent protection.
**Cost:** a longer licence text than MIT.

## Still open

| Question | How we'll settle it |
|---|---|
| Rust with Tauri, or something simpler? | Review, then prototypes |
| Our own screen control code, or an existing library? | Measure both on Windows |
| How do we avoid Windows warnings on early versions? | Check which signing options are open to a new project |
| What should someone with no key and no card start with? | Compare free options and their terms |
| How fast is it on an 8 GB laptop? | Measure it. Until then we publish no speed claims |
