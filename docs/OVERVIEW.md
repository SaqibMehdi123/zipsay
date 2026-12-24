# What Zipsay is, in plain words

## The idea

You tell your computer what you want, by typing or talking, and it does the clicking and typing for you. You watch it happen, and you can stop it or change your mind at any point.

Other apps do this already. OpenAI has a paid one called Skydive, and there are plenty of free, open-source ones. Their users keep running into the same problems, though. The app thinks its own mouse movement was you, so it stops. It clicks the wrong spot. It says "done" when nothing happened.

So Zipsay isn't trying to do everything. It's trying to be the one you can rely on:

- **It does a short list of everyday things really well.** [Twenty to begin with](TASKS.md).
- **It checks its own work.** If it isn't sure something worked, it says so.
- **It shows its scores.** Test results will be public, good or bad, next to the scores of similar apps.
- **It stays small.** A small download that sits quietly in the background.

Windows comes first. Mac and Linux come once Windows works properly.

## What using it will be like

This is the plan, not something you can do today.

**Setting it up.** Sara downloads Zipsay and installs it like any other app. It asks how she'd like to run it. She can use the built-in commands without any AI, or connect a model. It tells her plainly where her screen content would go with each choice.

**The quick stuff.** She presses a shortcut and says "open my Downloads folder". It opens almost straight away, because simple commands like this never need an AI model.

**Something bigger.** "Rename these three files by date and move them to Documents." Zipsay shows what it's about to do. She approves once. It gets on with it, highlights each thing it touches, and says when it's finished.

**Something risky.** "Reply to Ali and say I'll be late." Zipsay writes the draft, then waits. It won't send the message until she says yes, and it never treats silence as a yes.

**Changing her mind.** She grabs the mouse, or presses the stop key, and it stops.

**Afterwards.** She can open a simple list of everything it did. That list stays on her computer.

## Which AI it uses

You choose. Nothing is locked to one company.

| Option | Good to know |
|---|---|
| **Built-in commands** | No AI, no account, no internet. Fast, but only does set things |
| **Your own API key** | Claude, GPT, Gemini and others. You pay the provider directly |
| **A plan you already have** | ChatGPT and GitHub Copilot have official ways to do this. Claude and Google plans don't allow it in other apps, so those need an API key |
| **A free tier** | Costs nothing, but has daily limits, and some providers may use your data for training |
| **A model on your own computer** | Private and works offline. Slow on basic laptops, so this comes later |

## How it's put together

Think of it as a few helpers who each do one job and don't fully trust each other.

```
   You (typing or talking)
            |
        [ Planner ]  works out the steps, using built-in commands or your AI model
            |
        [ Gatekeeper ]  plain code, not AI. Allows it, asks you, or refuses
            |
        [ Hands ]  a separate program that reads the screen and clicks and types
            |
        [ Checker ]  looks at what really happened: done, failed or not sure
```

- **The Planner can suggest anything, but it can't touch your computer.** Everything goes through the Gatekeeper.
- **The Gatekeeper isn't an AI**, so a web page can't talk it into something.
- **The Hands are a separate program**, so the stop button can shut them down even if something is stuck.
- **It reads buttons and text directly from the app when it can.** That's quicker and more accurate than studying a picture of the screen, which is the backup.

It's written in Rust and uses Windows' own buttons and text boxes, so there's no hidden web browser taking up memory. Small prototypes still have to prove this works well.

## Staying safe

An app that controls your computer needs firm limits.

- Risky things, such as sending, deleting or installing, wait for your yes.
- Passwords and payments are always left to you.
- The AI can't press Zipsay's own approval buttons or change its settings.
- Nothing you say or do is sent to us. We don't run a server.

And one honest warning: a web page or email can contain hidden instructions meant to trick an AI. Nobody has fully solved that. We can limit the damage, but we can't promise it will never happen.

## Building it, step by step

| Phase | What we get at the end |
|---|---|
| 0. Research and plan | We know what to build and why |
| 1. Prototypes | Proof that the risky technical ideas work, or a change of plan |
| 2. Seeing and acting | It can read a window, press a button and check the result |
| 3. Safety and stopping | The Gatekeeper and stop key work before any AI is connected |
| 4. Built-in commands | A usable typed version that needs no AI |
| 5. AI models | It can plan bigger tasks with the model you choose |
| 6. Voice | Hold a key and talk |
| 7. The 20 tasks | All of them tested on real apps, with results published |
| 8. First public release | An installer anyone can try |
| 9. Later | Models on your own computer, then Mac, then Linux |

[PROGRESS.md](PROGRESS.md) shows where we are right now.

## Who it's for, and who's involved

- **Everyday Windows users** who want small jobs done faster.
- **People who find a mouse or keyboard difficult.** For them this can matter a lot, so it has to work well by keyboard, by voice and with a screen reader.
- **People who care about privacy** and want to choose where their screen content goes.
- **Contributors** who test it on their own computers, report what breaks and send fixes.
- **The maintainer**, who decides what goes in and keeps the scope small.
- **The AI companies**, whose rules and prices we have to respect.

## What it won't do

- Run hidden, or with administrator rights.
- Control games. Anti-cheat systems could ban you for it.
- Get past Windows security prompts or the lock screen.
- Promise things we haven't tested.
