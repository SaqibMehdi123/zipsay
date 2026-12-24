# The first 20 tasks

Zipsay starts small on purpose. These are the everyday jobs it has to do reliably before we add anything else.

This is a first draft. If a task you do every day is missing, open an issue.

| # | You say something like | It passes when |
|---|---|---|
| 1 | "Open Notepad" | Notepad is open and in front |
| 2 | "Switch to my browser" | The browser window is in front |
| 3 | "Close this window" | Only that window closes, and unsaved work is never thrown away |
| 4 | "Put these two windows side by side" | Both are visible, half the screen each |
| 5 | "Scroll down" | The page in front moves down, and nothing else does |
| 6 | "Type: see you at five" | Exactly that text is in the box you were using |
| 7 | "Copy this and paste it into Notepad" | The text in Notepad matches the original |
| 8 | "Undo that" | The last edit is reversed |
| 9 | "Search the web for train times to Lahore" | Search results for those words are showing |
| 10 | "Go to wikipedia.org" | That site is open |
| 11 | "Open a new tab" | One new tab is open and in front |
| 12 | "Find the word 'refund' on this page" | The first match is highlighted, or you're told there isn't one |
| 13 | "Open my Downloads folder" | File Explorer is showing Downloads |
| 14 | "Rename this file to budget" | The name changes and the file type stays the same |
| 15 | "Move these files to Documents" | Every file has moved, and nothing was overwritten |
| 16 | "Make a folder called Trips" | The folder exists in the place you're looking at |
| 17 | "Turn the volume down" | The volume is lower |
| 18 | "Turn on dark mode" | Windows is using dark mode |
| 19 | "Fill in this form with my name and city" | The right boxes are filled, and the form is **not** sent |
| 20 | "Write a reply saying I'll be late" | A draft is ready, and it is **not** sent until you say so |

## How we'll test them

- **On real apps, with real input.** A simulated app doesn't count towards the results.
- **By checking the outcome.** "The click was sent" is not a pass. We look at whether the thing actually happened.
- **Three possible results:** done, failed or not sure. Saying "done" when it wasn't is the worst result, so we count it separately.
- **Enough times to mean something.** Twenty clean runs in a row can still hide a failure rate of about 14%. To say a task works at least 95% of the time, we need about 60 clean runs in a row, or more runs if some fail.
- **The same for everyone.** We'll run similar apps through the same tasks, on the same computer and with the same model wherever possible.
- **In the open.** We'll publish the results, including the bad ones, with the computer, the app versions and the model used.

There are no results yet, because there is no app yet.
