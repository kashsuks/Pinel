# Chat with your Claude or ChatGPT account

The chat tab can use a Claude subscription or a ChatGPT plan instead of an
API key. Pinel runs each provider's official command-line tool, and that
tool handles sign-in, stores the tokens and refreshes them. Pinel never
reads those tokens or writes them to `providers.json`.

| Provider in Pinel     | Tool it runs        | Account                          |
|-----------------------|---------------------|----------------------------------|
| Claude Code account   | `claude`            | Claude Pro, Max, Team or Enterprise |
| Codex account         | `codex app-server`  | ChatGPT plan that includes Codex |

## Install

- **Claude Code:** follow <https://code.claude.com/docs/en/setup>.
- **Codex:** follow <https://developers.openai.com/codex/cli>.

Pinel looks for both on `PATH`, plus the usual install folders
(`~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`, `~/.npm-global/bin`,
`~/.bun/bin`, `~/.volta/bin`), so a copy you installed from a terminal is
found even when Pinel is opened from the Dock or a desktop launcher.

## Sign in

Open **Settings → Providers** and pick the account provider.

- **Codex account:** press **Sign in with ChatGPT**. Your browser opens
  Codex's own sign-in page. When you finish, Pinel checks the login and
  loads the models. If you already signed in with `codex login`, nothing
  else is needed.
- **Claude Code account:** run `claude auth login` in a terminal (Pinel's
  terminal works). **Copy Sign-in Command** copies the command for you.
  Then press **Check Again**. If you already use Claude Code, nothing else
  is needed.

A dot next to the provider's name means the login checked out.

## Use it

In the chat tab, open the model picker, choose **CC** (Claude Code) or **CX**
(Codex), and pick a model.

- Claude Code lists `opus`, `sonnet` and `haiku`. The CLI maps each one to
  the newest model in that family that your plan includes.
- Codex lists the models your account can use, as reported by Codex.

Follow-up messages continue the same Claude Code session or Codex thread.
If you switch a chat to an account provider partway through, Pinel sends
the earlier messages along with your next message so the model has the
context.

**Stop** cancels a reply that is still running. The chat stays usable.

## What the tools can do

Account chat is for conversation only:

- Claude Code runs with all built-in tools and MCP servers switched off.
- Codex runs in a read-only sandbox, and Pinel declines every request to
  run a command or change a file.
- Both run in `~/.config/pinel/account-chat/`, not in your open folder.
  They can't see your project unless you paste it into the chat.

## Usage and billing

Messages count against your subscription's usage limits, the same as using
the tools directly. When you reach a limit, Pinel shows the error and stops.
It never switches to paid API requests.

To keep it that way:

- Pinel removes `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`,
  `CLAUDE_CODE_USE_BEDROCK` and `CLAUDE_CODE_USE_VERTEX` from the
  environment it gives `claude`.
- Pinel refuses a Claude Code login that isn't a Claude subscription, such as
  `claude auth login --console`, and a Codex login made with an API key.

## Troubleshooting

| Message | What to do |
|---------|------------|
| `` `claude` was not found on PATH `` or `` `codex` was not found on PATH `` | Install the tool (see above), then press **Check Again**. If it lives somewhere unusual, start Pinel from a terminal where the command works. |
| Claude Code is signed out | Run `claude auth login`, then press **Check Again**. |
| Claude Code is signed in with console (firstParty) | That login bills an API key. Run `claude auth login --claudeai`. |
| Codex is signed out | Press **Sign in with ChatGPT**. |
| Codex is signed in with apiKey | Press **Sign in with ChatGPT** to replace the API key login. |
| Subscription limit reached | Wait for the limit to reset, or choose another provider for this chat. |
| Timed out waiting for ChatGPT sign-in | The browser sign-in took longer than 10 minutes. Press **Sign in with ChatGPT** again. |

Any other error is the tool's own message. Running the same model from the
tool directly (`claude -p "hi" --model sonnet` or `codex`) usually shows
more detail.
