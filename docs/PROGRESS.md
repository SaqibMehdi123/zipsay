# Progress

Last updated: 26 December 2026. Current phase: **2, seeing and acting**. There is no app yet.

## Where we are

| Phase | Status |
|---|---|
| 0. Research and plan | Done, apart from the open questions below |
| 1. Prototypes | Done, apart from the [open questions](#still-open) below |
| 2. Seeing and acting | In progress |
| 3. Safety and stopping | Partly built in phase 1: the stop key, noticing a person, the approval window |
| 4. Built-in commands | Not started |
| 5. AI models | Not started |
| 6. Voice | Not started |
| 7. The 20 tasks | Not started |
| 8. First public release | Not started |
| 9. Offline models, Mac, Linux | Later |

**Done**
- Name, repository and licence (first called Sayglide, renamed because a similar project had nearly the same name)
- Research into Skydive, similar apps, AI models, technology and security
- Direction: small, Windows-first, reliability before features
- Choice of technology
- The rules that tell a person's input from Zipsay's own, with tests
- The code that sends keyboard and mouse input, and a [probe](../crates/driver/examples/tag_probe.rs) that checks we can recognise it afterwards
- The emergency stop, with a [trial](../crates/app/examples/stop_trial.rs) that stops a busy or frozen driver again and again
- Stopping as soon as a person uses the mouse or keyboard, with a [trial](../crates/app/examples/takeover_trial.rs) that plays that person
- The windows, each with a trial: the [command bar](../crates/app/examples/bar_trial.rs), the [approval window](../crates/app/examples/approval_trial.rs), and the [status line and the frame](../crates/app/examples/status_trial.rs) around what's about to be used
- Reading what's in a window, with a [trial](../crates/driver/examples/see_trial.rs) that checks the app still works afterwards
- Pressing, filling in and scrolling, with a [trial](../crates/driver/examples/act_trial.rs) full of badly behaved buttons and boxes
- Clicking and scrolling with the mouse, with a [trial](../crates/app/examples/click_trial.rs) that checks every click lands on the right pixel and every typed letter arrives
- [Typing with the keyboard](#20-type-in-small-steps), for cells in Excel and boxes that can't be filled in directly
- [Reaching any cell in Excel](#21-ask-excel-itself-but-type-like-a-person), near or far, by its address
- The driver decision: we measured our own against an existing one in five apps, and [kept ours](#19-keep-our-own-driver)
- Automatic checks on every change: formatting, tests on Windows and Linux, licences and known vulnerabilities. Mac is checked once a week
- First draft of the [20 tasks](TASKS.md) and the [overview](OVERVIEW.md)

- [Faster steps](#22-look-less-and-only-once) in Chrome, Explorer and Excel
- [Reading, acting and typing in the separate driver program](#23-the-driver-asks-before-it-types), with a [trial](../crates/app/examples/turn_trial.rs) that stops it halfway

**In progress**
- Keeping a second driver ready, so that the next task can start at once after a stop

**Next**
- Leaving an app alone for the rest of the session once it has stopped answering
- Beginning to read as soon as the shortcut is pressed
- A settings window, once there is something to set (phase 5)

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

### 8. Test similar apps the same way
**Why:** a score means little on its own. We'll run the same 20 tasks on Zipsay and on similar apps, with the same computer and the same model wherever possible, and publish how we did it. The tests stay useful to everyone, even if our app doesn't take off.
**Cost:** more testing work, and we have to be fair. Anyone can check the method and ask for a correction.

### 9. Know when to stop
**Why:** the world doesn't need another app that's no better than what exists. After the first Windows test version, we'll compare it with the current version of [Opensky](https://github.com/saadkamal/opensky). Zipsay carries on only if it either:
- completes at least 10 percentage points more of the tasks, or
- does just as well in half the time.

We'll also stop if a small, signed Windows app publishes 90% or better on real apps before our test version is ready. In either case, we'll keep the tests going and send our fixes to Opensky.
**Cost:** we might stop. It's better to decide that now than to argue about it later.

### 10. Start without an account
**Why:** built-in commands work straight away. For bigger tasks with no key and no payment card, we plan to suggest Cloudflare's free tier, because it says it doesn't train on what you send. Free Gemini will be a choice with a clear warning, and hidden where Google doesn't allow it.
**Cost:** only a few larger tasks a day. We still have to test its speed and sign-up.

### 11. Rust and Windows' own controls
**Why:** none of the 20 tasks needs a chat window, so we don't need a built-in web browser to draw one. Windows' own text boxes also work with screen readers and other languages from the start.
**Cost:** plainer screens and more work by hand. If the prototype disappoints, we'll use Tauri for the settings and history screens.

### 12. Anything we didn't send counts as a person
**Why:** similar apps stop by mistake because they confuse their own input with yours, or they ignore people using an on-screen keyboard or remote control. We tag what we send and treat everything else as you, apart from noise such as a jittery mouse. Some drivers are reported to remove the tag, so we also announce each event first, and one announcement excuses one identical event.
**Tested:** all 1,200 tagged events came back intact on one Windows 11 laptop with an Alps touchpad driver. The scrolls were tiny ones, and other computers may behave differently.
We also played a person scrolling, typing, moving the mouse, tapping Shift and pressing the stop key, 25 times each. Zipsay stopped every time, for the right reason. With nobody there, it kept going for the full 5 seconds.
**If we can't see, we stop:** every key press and scroll we send has to come past our own input watcher. If one doesn't, a person's input might go unnoticed too, so the task ends.
**Cost:** a few tools that rewrite key presses may pause Zipsay when they shouldn't. Very slow mouse movement isn't noticed either, so the stop key has to work on its own.

### 13. The part that clicks and types is a separate program
**Why:** if it hangs, we can still end it. It only has permission for a quarter of a second at a time, and that permission comes from the same loop that listens for the stop key (Ctrl + Shift + Backspace). So if the listener hangs, the actions stop too. After a stop, that program is never used again. A new one takes over.
**Tested:** 1,000 stops in a row on one Windows 11 laptop, half of them with the program frozen first. Nothing was pressed later than 57 ms after a stop, and every key was let go within 127 ms. The slowest stop took 155 ms to finish completely. Shorter runs with the real stop key, and with half the processor kept busy, passed too.
**Not tested yet:** pressing the stop key while an app with administrator rights is in front, and other computers.
**Cost:** two programs to keep in step, and a short wait to start a new one.

### 14. Only a person can say yes
**Why:** a risky action waits for your yes, so nothing else may be able to give it. Any program can tell a normal Windows button that it was clicked. Ours asks Windows where each press really came from, and ignores the ones that programs send. It also ignores the first moment after the window appears, makes you scroll through long text first, and asks for a longer press when something can't be undone. Hidden characters are shown, so a program can't be made to look like a photo.
**Tested:** fake clicks, fake key presses, messages to the button and presses through Windows' accessibility tools were all refused. A real click and a real long press worked. With the check switched off, the first fake click got through, so the check is what stops them.
**Not tested yet:** the on-screen keyboard and other assistive tools. Windows says it treats trusted ones like real input, which is what we want.
**Cost:** a button we draw ourselves.

### 15. The bar is always ready, but hidden
**Why:** making a window takes time, and showing one doesn't. It opens with Ctrl + Shift + Space and gives the focus back when you're done.
**Tested:** in 95% of 50 tries on an 8 GB laptop, it was ready to type within 51 ms. It used 11 MB of memory. Urdu, Japanese and emoji came through correctly.
**Not tested yet:** typing with an input method such as the Japanese one, screens with different scaling, and a full screen reader.
**Cost:** it uses that memory all the time.

### 16. Read a little at a time, starting where you are
**Why:** asking for a whole window at once is faster, but it can freeze the app for good if one of its lists never ends. We ask for one thing at a time and stop after a quarter of a second. That's enough for roughly 70 to 200 things on our test laptop, so we start at the text box or button you're using and work outwards.
**Tested:** on one 8 GB laptop, with up to 60 reads per app, and with the reading program ended halfway five times:

| Window | Result |
|---|---|
| Test app with an endless list | Kept working. Asking for everything at once froze it |
| Paint with "Edit colours" open | Always answered within a quarter of a second |
| Excel with 20,000 rows | Always answered within a quarter of a second |
| Chrome, page with 300 rows | Always answered within a quarter of a second |
| Chrome, page with 5,000 rows | Stopped answering once per run, for about half a second |

The pause on the largest page is Chrome preparing it for accessibility tools. It also happens when nothing reads the page.
**Watch out:** in our first run on that page, Chrome stopped answering many times and 11 of our reads failed. It didn't happen again in the ten runs after that, and we don't know why it did.
**Also learned:** Chrome only shows a page's content once a program asks for it. That took about 0.3 seconds on the smaller page and 5 to 8 on the largest.
**Cost:** we may not see everything in a large window, so the app has to know that and look again elsewhere.

### 17. Look again before acting, and again afterwards
**Why:** a window can change between looking and pressing. So we first make sure that the button still has the same name and isn't greyed out or behind a dialog. We never touch password boxes. Afterwards we look for the result, and "nothing happened" is an answer we give.
**Tested:** on a test app with 150 ordinary actions, each confirmed by asking the control directly. A look, an action and a check together took 148 ms in the middle case and 282 ms or less in 95% of them. We also tried a slow button, a dead one, one that was renamed at the last moment, one that waits for its own dialog, and a box that throws your text away. All were reported correctly.
**In real apps:** the app itself, or a second look, confirmed what happened.

| App | Result |
|---|---|
| Chrome | Pressing, ticking, filling in and scrolling: 165 of 165 worked |
| Explorer | Choosing a file, opening a menu, scrolling and searching: 34 of 34 worked |
| Settings | Opening pages, scrolling and searching: 48 of 48 worked |
| Notepad | Filling in, opening menus and scrolling: 72 of 72 worked |
| Excel | Choosing cells, changing the view, and clicking and scrolling with the mouse: 100 of 100 worked. Cells are filled in with the [keyboard](#20-type-in-small-steps) |

**Excel's cells pretend:** they accept a text and give it back when asked, but it never reaches the sheet. So we only fill in real text boxes this way.
**Watch out:** once, a check in Chrome took 5 seconds instead of 1. We couldn't make it happen again. The first look at an app that has just opened also shows very little.
Notepad sometimes ignores the first request to scroll. If nothing moves within a quarter of a second, we now ask for the exact place one page further. That can't add a second page to a scroll that was only slow. The test app has a page that does the same.
**Cost:** a button can do anything, so often we can only say that something changed after the press.

### 18. The mouse is the last resort
**Why:** using the mouse moves your pointer, and a click lands on whatever is there. So we only use it where nothing else works, such as scrolling in Excel. Every click says where it goes, presses and lets go in one step, and is only sent if the right thing is on top at that spot. It never goes to Zipsay's own windows, so it can't press Yes or Stop for you.
**Tested:** 40 of 40 clicks on a small test window landed on the exact pixel, and clicks on our own window were refused. With either of those two checks switched off, the trials fail.
**Not tested yet:** screens with different scaling side by side.
**Cost:** your pointer moves while Zipsay works in some apps.

### 19. Keep our own driver
**Why:** before building on our own screen control code, we compared it with [Cua Driver](https://github.com/trycua/cua) 0.86.0, a well-known open-source one. The rules were set beforehand: ours had to be at least as accurate, and Paint had to survive being read. Otherwise we'd switch.
**Tested:** the same actions in the same five apps, on the same 8 GB laptop, taking turns. Each action ran 30 times, except searching in Explorer, which ran 15 times. A separate check decided whether it really happened. The times cover reading the window, acting, and reading it again.

| App | Worked: ours | Worked: Cua | Middle time: ours | Middle time: Cua | 95% within: ours | 95% within: Cua |
|---|---|---|---|---|---|---|
| Settings | 120 of 120 | 115 of 120 | 0.24 s | 0.40 s | 0.30 s | 0.50 s |
| Notepad | 120 of 120 | 120 of 120 | 0.28 s | 0.47 s | 0.36 s | 0.52 s |
| Chrome | 150 of 150 | 150 of 150 | 0.40 s | 0.82 s | 0.59 s | 1.05 s |
| Explorer | 135 of 135 | 135 of 135 | 0.44 s | 0.76 s | 0.53 s | 0.82 s |
| Excel | 150 of 150 | 150 of 150 | 0.60 s | 1.40 s | 0.84 s | 1.91 s |

Paint kept answering with both. With nobody at the computer, ours never thought that a person had taken over.
**What we missed:** we wanted 95% of these under half a second. Chrome, Explorer and Excel were still above that. [Later](#22-look-less-and-only-once) we got closer.
**What the comparison taught us:** in Notepad, ours first got 116 of 120, because of the ignored scroll described above. The table shows the runs after that fix.
**To be fair:** we wrote the test, and it was made for our driver first. Cua had its pointer animation, usage reporting and update check switched off, and we used the way of acting that worked best for it in each app. It also does things ours doesn't, such as working on a Mac or in a minimised window. These numbers say nothing about those. Except for Chrome, the times are the middle of several rounds.
**Another reason:** on Windows, Cua's clicks and key presses carry no mark, so we couldn't tell them from yours. Stopping the moment you take over depends on that.
**Cost:** we have to handle every odd app ourselves.

### 20. Type in small steps
**Why:** typed letters go to whatever has the keyboard at that moment, and that can change halfway. So we send at most 16 letters at a time, wait until the box really holds them, and check that the keyboard is still in the right box before sending more. We send letters, not keys, so every language and emoji works on any keyboard layout. Line breaks and tabs are refused, because Enter could send a message and Tab could jump to another box. We don't type while someone holds Ctrl, Shift, Alt or the Windows key.
**Excel is special:** a text that looks like a formula stays a text, and Excel can't finish "Apple" as "Applesauce" for you. Only there do we press Enter, because Excel needs it to keep the text.
**A new answer, "the app changed it":** Excel turns "1/2" into a date and "teh" into "the". We say so instead of calling it done.
**Tested:** in real apps, with a separate check of what really arrived. These times are only for typing and checking the result.

| App | Correct | Middle time |
|---|---|---|
| Excel | 45 of 45 | 0.18 s |
| Chrome | 36 of 36 | 0.09 s |
| Notepad | 42 of 42 | 0.40 s |
| Settings | 9 of 9 | 0.08 s |
| Explorer | 9 of 9 | 0.05 s |

The test app now also has a slow box, one that corrects your spelling, one that jumps to the password box, and an imitation of an Excel cell. We switched off nine protections one at a time, and the trial noticed eight. The ninth is a second check on the window in front, which Windows already covers by itself.
**What the tests caught:** our first version sent two more groups after a box had jumped to the password box, and in Notepad it said "done" one letter too early.
**Not tested yet:** typing while an input method, such as the Japanese one, is halfway through a word.
**Cost:** if a box jumps by itself, up to 15 letters can still land in the next one. And if typing is interrupted, a part of the text stays behind.

### 21. Ask Excel itself, but type like a person
**Why:** we first looked for cells the way a screen reader does. That only shows the cells in view, and it was slow and fragile. Excel also offers its own objects to other programs, as Microsoft [describes](https://learn.microsoft.com/en-us/windows/win32/api/oleacc/nf-oleacc-accessibleobjectfromwindow). They know every cell and answer in a few milliseconds. So we use them to find a cell, choose it and read it.
**Why we still type:** a value that a program puts in a cell can't be undone, and in our test it emptied the whole undo list. It also [skips the rules](https://learn.microsoft.com/en-us/answers/questions/5046522/validation-not-triggering) for what a cell may hold. Typing keeps both, and choosing a cell leaves the undo list alone.
**Never waiting forever:** now and then, Excel doesn't answer a question that arrives just after Enter. Our first version then waited for good, within the first dozen texts. Excel's objects are made for callers on a certain kind of thread, so we now ask from one of those, with a [time limit](https://learn.microsoft.com/en-us/windows/win32/api/objidl/nf-objidl-imessagefilter-messagepending) of half a second, and then ask again.
**Tested:** in Excel 16, with Excel's own answer as the truth.

| What | Correct | Middle time |
|---|---|---|
| Choosing a random cell, near or up to a million rows away | 8 of 8 | 0.09 s |
| Typing into a random cell | 16 of 16 | 0.21 s |
| Typing one text after another | 116 of 116 | 0.13 s |
| Odd cases | 33 of 33 | |

The odd cases are things like frozen rows, hidden rows, merged cells, a locked sheet, a cell under a chart, a value that isn't allowed, and a person who is typing in another cell. We switched off four protections one at a time, and the trial noticed each of them.
**Cost:** this only works in Excel. Other spreadsheets need their own way. When Excel leaves a question open, typing takes about 0.7 s.

### 22. Look less, and only once
**Why:** almost all the time goes into the app answering our questions. So we ask fewer. The look that checks one action is also the look that begins the next. And we don't look inside things that rarely hold anything new, such as a link, a closed folder or the toolbars of Office apps, unless we can't find what we need.
**Tested:** the same actions as in the [comparison](#19-keep-our-own-driver), in one run of 45 to 50 per app. All of them worked, except for one press in Explorer that the separate check couldn't confirm. As before, the times cover reading, acting and reading again.

| App | Middle: before | Middle: now | 95% within: before | 95% within: now | Middle when the last look is reused |
|---|---|---|---|---|---|
| Chrome | 0.40 s | 0.38 s | 0.59 s | 0.47 s | 0.20 s |
| Explorer | 0.44 s | 0.46 s | 0.53 s | 0.54 s | 0.23 s |
| Excel | 0.60 s | 0.26 s | 0.84 s | 0.63 s | 0.15 s |

**What we missed:** the goal was 95% under half a second. Chrome is there. Explorer isn't, because everything in its window is worth reading. In Excel, the buttons at the top still take about 0.63 s. We accept both, because every next step is a lot faster.
**Tried and dropped:** Windows 11 can [read many things in one request](https://learn.microsoft.com/en-us/uwp/api/windows.ui.uiautomation.core.coreautomationremoteoperation?view=winrt-22621). It was fast, but it missed a part of what's there in all three apps.
**When the laptop is out of memory:** all of this gets slower, and Excel needed up to 2 seconds. It also showed a mistake: when an app was too slow to answer, we sometimes said that nothing had happened, although it did happen a little later. Doing it again would then do it twice. Now we only say "nothing happened" when the app itself says so, and otherwise that it isn't answering.
**Still to do:** the trial with badly behaved controls has to pass three times in a row on a laptop with enough free memory. That day it passed about half the time, and the version from before these changes failed in the same way.

### 23. The driver asks before it types
**Why:** reading and pressing now also happen in the [separate program](#13-the-part-that-clicks-and-types-is-a-separate-program), so the stop key ends those too. That program decides by itself when to send the next letters or click. But Zipsay has to know about them beforehand, or it would take them for yours. So the driver asks each time, Zipsay announces it, and only then may it go out. Zipsay can also say no.
**Also refused:** looking at Zipsay's own windows, so that nothing can press Yes through us, and acting on a look from too long ago.
**Tested:** on a small test window, 60 of 60 actions worked, with a middle time of 0.14 s. We stopped it ten times while it typed a long text, five times with the stop key and five times as a person pressing a key. It ended within 9 ms each time, and nothing arrived afterwards. The [earlier trials](#13-the-part-that-clicks-and-types-is-a-separate-program) for stopping, taking over and clicking still pass. With the rule about our own windows switched off, the trial fails.
**What the test caught:** once, the driver said that it had stopped, but was still closing 2 seconds later. It now ends at once, and Zipsay ends it if it doesn't.
**Cost:** one more round trip for every 16 letters.

## Still open

| Question | How we'll settle it |
|---|---|
| Can our tests build on [Windows Agent Arena](https://github.com/microsoft/WindowsAgentArena)? | Look at it before writing our own |
| How do we avoid Windows warnings on early versions? | Check which signing options are open to a new project |
| How fast is it on an 8 GB laptop? | Measure it. Until then we publish no speed claims |
