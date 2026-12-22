# EH3D-PHOENIX-PCB: bounded assistance

`phoenix ai` is the one place where the program can hand a question to a model that is not part of it. It is **off**. It is a prototype of the interface and of its limits: nothing was tried against a real service, and the only provider that ships answers on this computer.

What it is for: a person asks for an opinion on a design ("are the gaps of this board wide enough for 230 V?") and gets back a **proposal to review**: notes, and values of design rules that are only written down. A proposal is never applied, and the assistance never creates or starts a machine job (a print, a cut, a milling run or a pick-and-place job): a reply that asks for anything but a note or a rule value is refused whole.

## What leaves this computer

Only the data of one operation, and only after that operation was confirmed:

| Data | When |
|---|---|
| The text of the task, as typed after `--task` (up to 2000 characters) | always |
| Seven counts of a board: layers, nets, footprints, components, tracks, vias and zones | only when `--board FILE` is given |

Nothing else: no net names, references, values, coordinates, file names, file contents or paths, and nothing about the computer. `phoenix ai preview` prints these bytes exactly as they would be sent. The size is bounded by `max_payload_bytes`; a larger operation is not sent.

## The three words

```
phoenix ai status  [--config FILE] [--lang xx]
phoenix ai preview --task TEXT [--board FILE] [--config FILE] [--lang xx]
phoenix ai ask     --task TEXT [--board FILE] --confirm CODE [--out FILE] [--config FILE] [--lang xx]
```

- `status` shows the provider, the limits and whether a key and a log are set. It sends nothing.
- `preview` shows the exact data, the provider and a **confirmation code** of 12 hexadecimal digits. It sends nothing and writes nothing.
- `ask` sends the data only when `--confirm` is the code that `preview` gives for the same task, board and provider. Each operation is confirmed one by one: the code is the start of the SHA-256 of the provider, the program named for it and the data, so a different task, a different board or a different provider is another code, and a code is not valid for anything else. There is no setting that turns the confirmation off.

`ask` prints the proposal; with `--out FILE` it also writes it as JSON (`phoenix-ai-proposal/1`, with `"applied": false`) to a file that must not exist. The text of `status`, `preview` and the proposal, and the titles of the codes, are in the eight languages of the suite (`--lang`); the European Portuguese texts were not reviewed by a native speaker.

## The settings

`config/ai.cfg` ships with every line at its default, and the default is `provider = off`: while it is off, `ask` ends with `PHOENIX-AI-001` before it reads a board or opens any file.

| Line | Meaning |
|---|---|
| `provider` | `off` (nothing is sent), `simulated` (a fixed note made on this computer; nothing leaves it) or `command` (an external provider, below) |
| `command`, `arg` | the program of the external provider (an absolute path) and its arguments |
| `key_file` | the file with the key |
| `log_file` | a file where one line of JSON is appended for each operation that was sent |
| `max_payload_bytes` | the most data one operation may send (default 16384) |
| `max_reply_bytes` | the most reply that is read (default 65536) |
| `timeout_ms` | the longest wait for the provider (default 20000, at most 120000) |
| `max_suggestions`, `max_text_chars` | the most suggestions in a reply (50) and the longest text of one (500) |

A line that is not understood, and a key written in the settings, end with `PHOENIX-AI-007`.

## The external provider

With `provider = command` the program names a program of yours, the **bridge**, and starts it only for a confirmed operation:

- it gets the data on its standard input and must write the reply on its standard output;
- its environment is empty, except for the key as `PHOENIX_AI_KEY` (when `key_file` is set) and, on Windows, the folder of the system;
- it is stopped when it goes over `timeout_ms` or writes more than `max_reply_bytes`;
- its standard error is read and thrown away: it is never shown and never logged;
- a program that ends with an exit code other than 0 gives nothing.

This program opens no connection of its own and carries no library of networking (`crates/eh3d-phoenix-cli/tests/no_network.rs` checks it). If the bridge talks to a service, that is what it does, with the data you confirmed and nothing else: what the service does with them is outside this program, so read the terms of the service before you point a bridge at it. A direct connection from the program to a service, without a bridge, is not built: it would need a library of networking and its own decision.

The request is `{"format":"phoenix-ai-request/1","task":"...","board":null}` (`board` is an object of the seven counts when a board is given). The reply must be exactly:

```
{"format":"phoenix-ai-reply/1","suggestions":[
  {"kind":"note","text":"..."},
  {"kind":"rule","text":"...","rule":"min_clearance","to_nm":200000}
]}
```

`rule` is one of `min_track_width`, `min_clearance`, `min_via_diameter` and `min_via_drill`, and `to_nm` is a whole number from 0 to 100000000. Any other field, kind or value, a text that is empty, longer than `max_text_chars` or with control characters, more suggestions than `max_suggestions`, or a reply that is not that JSON, ends with `PHOENIX-AI-006` and nothing of it is used.

## The key

- It is in a file of its own, named by `key_file`: one line, no spaces, up to 4096 bytes, a plain file (not a link).
- The file must be **outside any repository**: the program looks for a `.git` in the folders above it and refuses the file (`PHOENIX-AI-008`).
- It is read only for a confirmed operation, kept in memory only to start the bridge, and never printed: not on the screen, not in an error, not in the log and not in the proposal. Its type prints as `Secret(***)`.
- `config/ai.cfg` is in the repository: never write a key there.

## The log

With `log_file` set, one line is appended for each operation that was sent (also when it failed): the provider, the SHA-256 and the size of the data, the outcome (`ok` or the code of the failure) and the size of the reply. The data themselves, the reply and the key are never written. The log is opened before anything is sent: if it cannot be opened, the operation is not sent.

## When something goes wrong

The assistance fails closed: not confirmed, off, too large, a provider that cannot be started, is slow, is loud, ends with an error or sends a reply that is not allowed all end with a code (`docs/ERROR_CODES.md`, `PHOENIX-AI-001` to `010`), exit code 1 (2 for a wrong option), no proposal and no file. Nothing is retried.

## What was and was not tried

The tests (`crates/eh3d-phoenix-cli/tests/ai.rs` and the unit tests of `src/ai.rs`) use a provider that is a double: the program itself in a mode for the tests, and a scripted provider in the unit tests. They check the off default, that nothing is asked without the code, that the key reaches the bridge and never the output, the log or the proposal, the limits of time, size and reply, and the refusal of every reply that is not exactly the format. **Nothing was tried against a real service, and no real model was asked.** The state is prototype, evidence simulator (PPCB-025).
