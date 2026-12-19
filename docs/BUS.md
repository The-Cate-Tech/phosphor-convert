# The Phosphor bus

Off by default. When on (Preferences, or `--bus` for one run), Convert listens
on `$XDG_RUNTIME_DIR/phosphor-convert.sock`, mode 0600, so only your user can
connect. It never falls back to `/tmp`.

One JSON object per line in, one per line out:

```json
{"id": 1, "tool": "probe", "args": {"path": "/home/me/Videos/clip.mov"}}
{"id": 1, "ok": true, "result": {"file": {...}, "summary": "Video · 0:20 · 1280×720 · 7.3 MB", "goals": ["small", "phone", "mp3", "clip"]}}
```

| Tool | Does |
|---|---|
| `presets` | lists the goals, what each takes and makes, and default options |
| `probe` | describes a file and which goals can take it |
| `propose_job` | adds a **proposed** job to the queue. It does not run. |
| `queue_status` | jobs with state, progress, output or error |

`phosphor-convert --tool-schema` prints these as OpenAI-style function
definitions for a local model.

## The fence

- Paths are resolved (symlinks followed) and must be regular files inside your
  home folder or under `/run/media`, `/media` or `/mnt`.
- Output always goes next to the original, under a new name. A proposal can't
  choose where files land, can't overwrite anything, and can't start itself.
- Proposals show "Proposed by Phosphor" and the reason given (300 characters
  at most) with **Start** and **Dismiss**.
- There is no tool to start, cancel or delete anything. That's deliberate.
