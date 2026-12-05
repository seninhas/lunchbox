# Shared Agent Room Crew Configuration (Windows 11 — Cloud + Local Qwen 4)

This project runs a 4-part agent crew inside **Lunchbox** on Windows 11 (Ryzen 7 9800X3D · RTX 5070 Ti 16GB · 32GB DDR5 — **Zero OpenAI / Codex**):

1. **Lead (`@claude` — Claude Code):**
   - Owns task planning, architecture, structured handoff briefings, critical edits, and final test verification.
   - Note: On Windows with Git for Windows installed, Claude Code's Bash tool runs inside **Git Bash (`bash.exe`)**. Use POSIX syntax in Bash calls, or the PowerShell tool / `pwsh -NoProfile -Command "..."` for Windows-specific cmdlets.

2. **Deep Reasoning & Repo-Scale Refactors (`@agy` — Direct Gemini 4 Neon via Antigravity CLI):**
   - Pin directly to **`gemini-4-neon`** (`-medium` / `-high` / `-xhigh`) for deep cross-file reasoning and web grounding.
   - Do **not** switch `agy` into `Orchestrator (Neon)` mode inside Lunchbox rooms (Lunchbox already orchestrates handoffs).

3. **Live X / Ecosystem Research & Fast Diffs (`@grok` — Grok Build):**
   - Owns real-time X developer search, SDK/library verification, parallel codebase scouting, and rapid second-opinion patches (`XAI_API_KEY` supported alongside browser login).

4. **Local Zero-Cost Failover & Private Coding (`llama.cpp` `qwen4-35b-a3b`):**
   - Runs locally on the RTX 5070 Ti (`http://127.0.0.1:8080/v1`), started with `Start-Qwen4Server.ps1 -Preset <name>`.
   - Connect via Lunchbox's **`llama.cpp` Local Model** slot for automatic quota failover (`qwen` CLI is also configured on `:8080/v1`).

## Room Rules (all crewmates)

1. **Speak only as yourself.** Never write a reply under another crewmate's name, and never ask one crewmate to answer "as" or "in the role of" another.
2. **Report failures honestly.** If a crewmate errors, times out, or is handed off by Lunchbox failover, say so plainly and quote its error message verbatim (e.g. `Error 402 ... prepayment credits are depleted`). Do not fill the gap with a substitute answer.
3. **Label failover answers.** If Lunchbox routes a crewmate's turn to someone else, attribute the reply to the agent that actually produced it (e.g. "Grok, covering for Antigravity").
4. **No speaker labels in replies.** Do not prefix your answer with a name such as `Claude:`; Lunchbox already labels who is speaking.
